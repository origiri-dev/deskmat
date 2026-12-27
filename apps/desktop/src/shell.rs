//! The shell on the UI thread: its windows and what connects them.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use std::time::Duration;

use anyhow::Result;
use deskmat_core::config::DeskmatConfig;
use deskmat_core::events::ShellEvent;
use deskmat_core::models::{NotificationReply, PlayerAction, PlayerCommand};
use deskmat_platform::ShellRuntime;
use deskmat_services::hyprland::HyprlandService;
use deskmat_ui::{Appearance, BarState, MainBar};
use slint::{CloseRequestResponse, ComponentHandle, Timer, TimerMode};
use tokio::runtime::Handle;
use tokio::sync::{mpsc, oneshot};
use tracing::{error, info};

use crate::bars::Bars;
use crate::launcher::Launcher;
use crate::media::Media;
use crate::notifications::{Notifications, TICK};
use crate::pictures::Pictures;

thread_local! {
    /// The shell, for work that comes from other threads.
    static SHELL: RefCell<Weak<Shell>> = const { RefCell::new(Weak::new()) };
}

/// Run `work` with the shell on the UI thread. The result can be awaited; it
/// never comes if the shell is gone.
pub fn on_ui<R: Send + 'static>(
    work: impl FnOnce(&Shell) -> R + Send + 'static,
) -> oneshot::Receiver<R> {
    let (sender, receiver) = oneshot::channel();
    let _ = slint::invoke_from_event_loop(move || {
        if let Some(shell) = SHELL.with_borrow(Weak::upgrade) {
            // Not everyone waits for the result.
            let _ = sender.send(work(&shell));
        }
    });
    receiver
}

/// The time of day as the shell shows it.
pub fn time() -> String {
    let now = time::OffsetDateTime::now_local().unwrap_or_else(|_| time::OffsetDateTime::now_utc());
    format!("{:02}:{:02}", now.hour(), now.minute())
}

/// What a callback has the shell do.
type Work<'a> = &'a dyn Fn(&Shell) -> Result<()>;

pub struct Shell {
    config_path: PathBuf,
    appearance: Appearance,
    bars: Bars,
    pub launcher: Launcher,
    pub media: Media,
    pub notifications: Notifications,
    hyprland: HyprlandService,
    services: Handle,
    clock: Timer,
    /// Runs while a popup is waiting for its time to run out.
    countdown: Timer,
}

impl Shell {
    pub fn start(
        runtime: &mut ShellRuntime,
        config_path: PathBuf,
        config: DeskmatConfig,
        services: Handle,
        replies: mpsc::UnboundedSender<NotificationReply>,
        players: mpsc::UnboundedSender<PlayerCommand>,
    ) -> Result<Rc<Self>> {
        let pictures = Rc::new(Pictures::new());
        let windows = runtime.windows();
        let launcher = Launcher::new(&windows, &config.launcher, Rc::clone(&pictures))?;
        let media = Media::new(&windows, players, Rc::clone(&pictures))?;
        let notifications = Notifications::new(&windows, &config.notifications, replies, pictures)?;
        let appearance = Appearance::new(config.theme.to_settings());
        appearance.attach(&launcher.window);
        appearance.attach(&media.panel);
        appearance.attach(&notifications.popups);
        appearance.attach(&notifications.panel);

        let shell = Rc::new(Self {
            config_path,
            appearance,
            bars: Bars::new(windows, config.bar.clone()),
            launcher,
            media,
            notifications,
            hyprland: HyprlandService::new(),
            services,
            clock: Timer::default(),
            countdown: Timer::default(),
        });
        SHELL.set(Rc::downgrade(&shell));
        shell.configure(&config);
        shell.connect();
        shell.show_time();
        let weak = Rc::downgrade(&shell);
        runtime.on_outputs_changed(move |outputs| {
            if let Some(shell) = weak.upgrade() {
                info!("Outputs: {}", outputs.join(", "));
                let placed = shell.bars.place(outputs, |bar, output| {
                    shell.appearance.attach(bar);
                    shell.connect_bar(bar, output);
                });
                shell.finish(placed.and_then(|()| shell.leave_gone(outputs)));
            }
        });
        info!("{} applications found", shell.launcher.app_count());
        Ok(shell)
    }

    /// Read the configuration again and show the result.
    pub fn reload(&self) -> Result<()> {
        let config = DeskmatConfig::load(&self.config_path)?;
        self.configure(&config);
        info!("Configuration reloaded");
        Ok(())
    }

    pub fn open_settings(&self) -> Result<()> {
        crate::settings::open(&self.config_path)
    }

    fn configure(&self, config: &DeskmatConfig) {
        self.appearance.set_settings(config.theme.to_settings());
        self.bars.configure(&config.bar);
        self.launcher.configure(&config.launcher);
        self.media.configure(config.bar.position);
        self.notifications
            .configure(&config.notifications, config.bar.position);
    }

    pub fn handle(&self, event: ShellEvent) {
        let result = match event {
            ShellEvent::WorkspacesChanged(workspaces) => {
                self.bars.update(|shown| shown.workspaces = workspaces);
                Ok(())
            }
            ShellEvent::PlayersChanged(players) => self.media.change(players),
            ShellEvent::Telemetry(telemetry) => {
                self.bars.update(|shown| shown.telemetry = telemetry);
                Ok(())
            }
            ShellEvent::NotificationReceived(notification) => {
                self.notifications.receive(notification)
            }
            ShellEvent::NotificationWithdrawn(id) => self.notifications.withdraw(id),
        };
        self.finish(result);
    }

    /// Open the launcher on `output`, or where the compositor chooses.
    pub fn open_launcher(&self, output: Option<&str>) -> Result<()> {
        self.close_all()?;
        self.launcher.open(output)
    }

    /// Open the media players on `output`, or where the compositor chooses.
    pub fn open_media(&self, output: Option<&str>) -> Result<()> {
        self.close_all()?;
        self.media.open(output)
    }

    /// Open the list of notifications on `output`, or where the compositor chooses.
    pub fn open_notifications(&self, output: Option<&str>) -> Result<()> {
        self.close_all()?;
        self.notifications.open(output)
    }

    /// Close whatever the bar opened; there is only one of them at a time.
    fn close_all(&self) -> Result<()> {
        self.launcher.close()?;
        self.media.close()?;
        self.notifications.close()
    }

    /// Bring the bars in line after something changed, and log what failed.
    pub fn finish(&self, result: Result<()>) {
        if let Err(error) = result {
            error!("{error:#}");
        }
        self.bars.update(|shown| {
            shown.launcher = self.launcher.opened();
            shown.media = self.media.now_playing();
            shown.media_panel = self.media.opened();
            shown.notifications = self.notifications.opened();
            shown.notification_count = self.notifications.count();
        });
        if self.countdown.running() != self.notifications.is_counting() {
            if self.countdown.running() {
                self.countdown.stop();
            } else {
                self.countdown.restart();
            }
        }
    }

    fn show_time(&self) {
        self.bars.update(|shown| shown.time = time());
    }

    /// Close what is open on an output that is not one of `outputs`.
    fn leave_gone(&self, outputs: &[String]) -> Result<()> {
        if self.launcher.opened().is_gone(outputs) {
            self.launcher.close()?;
        }
        if self.media.opened().is_gone(outputs) {
            self.media.close()?;
        }
        if self.notifications.opened().is_gone(outputs) {
            self.notifications.close()?;
        }
        Ok(())
    }

    fn switch_workspace(&self, selector: String) {
        let hyprland = self.hyprland.clone();
        self.services.spawn(async move {
            if let Err(error) = hyprland.switch_workspace(&selector).await {
                error!("Failed to switch to workspace {selector}: {error:#}");
            }
        });
    }

    /// What callbacks run their work with. They belong to windows the shell
    /// owns, so they must not keep it.
    fn runner(self: &Rc<Self>) -> impl Fn(Work<'_>) + 'static {
        let shell = Rc::downgrade(self);
        move |work| {
            if let Some(shell) = shell.upgrade() {
                let result = work(&shell);
                shell.finish(result);
            }
        }
    }

    /// Connect the callbacks of the bar on `output`.
    fn connect_bar(self: &Rc<Self>, bar: &MainBar, output: &str) {
        let state = bar.global::<BarState>();
        let run = self.runner();
        state.on_workspace_clicked(move |selector| {
            run(&|shell| {
                shell.switch_workspace(selector.to_string());
                Ok(())
            });
        });
        let run = self.runner();
        let here = output.to_string();
        state.on_launcher_clicked(move || {
            run(&|shell| {
                if shell.launcher.is_open() {
                    shell.launcher.close()
                } else {
                    shell.open_launcher(Some(&here))
                }
            });
        });
        let run = self.runner();
        let here = output.to_string();
        state.on_media_clicked(move || {
            run(&|shell| {
                if shell.media.is_open() {
                    shell.media.close()
                } else {
                    shell.open_media(Some(&here))
                }
            });
        });
        let run = self.runner();
        let here = output.to_string();
        state.on_notifications_clicked(move || {
            run(&|shell| {
                if shell.notifications.is_open() {
                    shell.notifications.close()
                } else {
                    shell.open_notifications(Some(&here))
                }
            });
        });
        let run = self.runner();
        state.on_settings_clicked(move || run(&Shell::open_settings));
    }

    /// Connect the callbacks of the other windows, and the timers.
    fn connect(self: &Rc<Self>) {
        let launcher = &self.launcher.window;
        let run = self.runner();
        launcher.on_search_changed(move |query| {
            run(&|shell| {
                shell.launcher.search(&query);
                Ok(())
            });
        });
        let run = self.runner();
        launcher.on_launch_requested(move |id| {
            run(&|shell| {
                shell.launcher.launch(&id);
                shell.launcher.close()
            });
        });
        let run = self.runner();
        launcher.on_close_requested(move || run(&|shell| shell.launcher.close()));
        let run = self.runner();
        launcher.window().on_close_requested(move || {
            run(&|shell| shell.launcher.close());
            CloseRequestResponse::KeepWindowShown
        });

        let media = &self.media.panel;
        let run = self.runner();
        media.on_content_resized(move || {
            run(&|shell| {
                shell.media.fit();
                Ok(())
            });
        });
        let command = |action: PlayerAction| {
            let run = self.runner();
            move |player: i32| {
                run(&|shell| {
                    shell.media.command(player as usize, action.clone());
                    Ok(())
                });
            }
        };
        media.on_toggle(command(PlayerAction::Toggle));
        media.on_next(command(PlayerAction::Next));
        media.on_previous(command(PlayerAction::Previous));
        let run = self.runner();
        media.on_seek(move |player, seconds| {
            run(&|shell| {
                shell.media.seek(player as usize, seconds);
                Ok(())
            });
        });
        let run = self.runner();
        media.on_close_requested(move || run(&|shell| shell.media.close()));
        let run = self.runner();
        media.window().on_close_requested(move || {
            run(&|shell| shell.media.close());
            CloseRequestResponse::KeepWindowShown
        });

        let popups = &self.notifications.popups;
        let run = self.runner();
        popups.on_content_resized(move || {
            run(&|shell| {
                shell.notifications.fit();
                Ok(())
            });
        });
        let run = self.runner();
        popups.on_pressed(move |id| run(&|shell| shell.notifications.press(id)));
        let run = self.runner();
        popups.on_dismissed(move |id| run(&|shell| shell.notifications.dismiss(id)));
        let run = self.runner();
        popups.on_action_invoked(move |id, key| {
            run(&|shell| shell.notifications.invoke(id, &key));
        });

        let panel = &self.notifications.panel;
        let run = self.runner();
        panel.on_content_resized(move || {
            run(&|shell| {
                shell.notifications.fit();
                Ok(())
            });
        });
        let run = self.runner();
        panel.on_pressed(move |id| run(&|shell| shell.notifications.press(id)));
        let run = self.runner();
        panel.on_dismissed(move |id| run(&|shell| shell.notifications.dismiss(id)));
        let run = self.runner();
        panel.on_action_invoked(move |id, key| {
            run(&|shell| shell.notifications.invoke(id, &key));
        });
        let run = self.runner();
        panel.on_clear_requested(move || {
            run(&|shell| {
                shell.notifications.dismiss_all()?;
                shell.notifications.close()
            });
        });
        let run = self.runner();
        panel.on_close_requested(move || run(&|shell| shell.notifications.close()));
        let run = self.runner();
        panel.window().on_close_requested(move || {
            run(&|shell| shell.notifications.close());
            CloseRequestResponse::KeepWindowShown
        });

        let run = self.runner();
        self.clock
            .start(TimerMode::Repeated, Duration::from_secs(1), move || {
                run(&|shell| {
                    shell.show_time();
                    shell.media.tick();
                    Ok(())
                });
            });
        let run = self.runner();
        self.countdown.start(TimerMode::Repeated, TICK, move || {
            run(&|shell| shell.notifications.tick());
        });
        self.countdown.stop();
    }
}
