//! The shell on the UI thread: its windows and what connects them.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use std::time::Duration;

use anyhow::Result;
use deskmat_core::config::DeskmatConfig;
use deskmat_core::events::ShellEvent;
use deskmat_core::models::{
    AudioChange, AudioCommand, BrightnessCommand, NotificationReply, PlayerAction, PlayerCommand,
    PowerAction, TrayCommand,
};
use deskmat_platform::ShellRuntime;
use deskmat_services::hyprland::HyprlandService;
use deskmat_services::power;
use deskmat_ui::{Appearance, BarState, MainBar, PanelState};
use slint::{CloseRequestResponse, ComponentHandle, SharedString, Timer, TimerMode};
use tokio::runtime::Handle;
use tokio::sync::{mpsc, oneshot};
use tracing::{error, info};

use crate::applications::Applications;
use crate::audio::{Sound, target};
use crate::bars::{Bars, Button};
use crate::brightness::Brightness;
use crate::clock::Calendar;
use crate::display::Display;
use crate::launcher::Launcher;
use crate::lock;
use crate::media::Media;
use crate::notifications::{Notifications, TICK};
use crate::panel::Place;
use crate::pictures::Pictures;
use crate::power::{Power, action};
use crate::taskbar::{Choice, Taskbar, WindowRequest};
use crate::tray::Tray;
use deskmat_core::clock::Moment;

thread_local! {
    /// The shell, for work that comes from other threads.
    static SHELL: RefCell<Weak<Shell>> = const { RefCell::new(Weak::new()) };
}

/// Run `work` with the shell, on the UI thread already.
pub fn with(work: impl FnOnce(&Shell)) {
    if let Some(shell) = SHELL.with_borrow(Weak::upgrade) {
        work(&shell);
    }
}

/// Run `work` with the shell on the UI thread. The result can be awaited; it
/// never comes if the shell is gone.
pub fn on_ui<R: Send + 'static>(
    work: impl FnOnce(&Shell) -> R + Send + 'static,
) -> oneshot::Receiver<R> {
    let (sender, receiver) = oneshot::channel();
    let _ = slint::invoke_from_event_loop(move || {
        with(|shell| {
            // Not everyone waits for the result.
            let _ = sender.send(work(shell));
        });
    });
    receiver
}

/// What a callback has the shell do beside a button on the bar.
type WorkAt = fn(&Shell, &str, Place) -> Result<()>;

/// What a callback has the shell do.
type Work<'a> = &'a dyn Fn(&Shell) -> Result<()>;

/// How the shell reaches the services.
pub struct Services {
    pub runtime: Handle,
    pub replies: mpsc::UnboundedSender<NotificationReply>,
    pub players: mpsc::UnboundedSender<PlayerCommand>,
    pub audio: mpsc::UnboundedSender<AudioCommand>,
    pub tray: mpsc::UnboundedSender<TrayCommand>,
    pub brightness: mpsc::UnboundedSender<BrightnessCommand>,
}

pub struct Shell {
    config_path: PathBuf,
    appearance: Appearance,
    bars: Bars,
    pub applications: Rc<Applications>,
    taskbar: Taskbar,
    pub launcher: Launcher,
    calendar: Calendar,
    pub sound: Sound,
    pub brightness: Brightness,
    pub power: Power,
    pub media: Media,
    pub notifications: Notifications,
    tray: Tray,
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
        services: Services,
    ) -> Result<Rc<Self>> {
        let pictures = Rc::new(Pictures::new());
        let windows = runtime.windows();
        let applications = Rc::new(Applications::new());
        let taskbar = Taskbar::new(&windows, Rc::clone(&applications), Rc::clone(&pictures))?;
        let launcher = Launcher::new(
            &windows,
            &config.launcher,
            Rc::clone(&applications),
            Rc::clone(&pictures),
        )?;
        let calendar = Calendar::new(&windows)?;
        let display = Rc::new(Display::new(&windows)?);
        let sound = Sound::new(
            &windows,
            services.audio,
            Rc::clone(&display),
            Rc::clone(&pictures),
        )?;
        let brightness = Brightness::new(&windows, services.brightness, Rc::clone(&display))?;
        let power = Power::new(&windows)?;
        let media = Media::new(&windows, services.players, Rc::clone(&pictures))?;
        let tray = Tray::new(&windows, services.tray, Rc::clone(&pictures))?;
        let notifications =
            Notifications::new(&windows, &config.notifications, services.replies, pictures)?;
        let appearance = Appearance::new(config.theme.to_settings());
        appearance.attach(&taskbar.menu.0.window);
        appearance.attach(&launcher.window);
        appearance.attach(&calendar.panel.window);
        appearance.attach(&sound.panel.window);
        appearance.attach(&display.window);
        appearance.attach(&brightness.panel.window);
        appearance.attach(&power.window);
        appearance.attach(&media.panel.window);
        appearance.attach(&tray.menu.0.window);
        appearance.attach(&notifications.popups);
        appearance.attach(&notifications.panel.window);

        let shell = Rc::new(Self {
            config_path,
            appearance,
            bars: Bars::new(windows, config.bar.clone()),
            applications,
            taskbar,
            launcher,
            calendar,
            sound,
            brightness,
            power,
            media,
            notifications,
            tray,
            hyprland: HyprlandService::new(),
            services: services.runtime,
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
                let placed = shell.bars.put_on(outputs, |bar, output| {
                    shell.appearance.attach(bar);
                    shell.connect_bar(bar, output);
                });
                shell.brightness.find();
                shell.finish(placed.and_then(|()| shell.leave_gone(outputs)));
            }
        });
        info!("{} applications found", shell.applications.all().len());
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
        self.taskbar.configure(&config.taskbar, &config.bar);
        self.launcher.configure(&config.launcher);
        self.calendar.panel.configure(&config.bar);
        self.sound.panel.configure(&config.bar);
        self.brightness.panel.configure(&config.bar);
        self.media.panel.configure(&config.bar);
        self.tray.menu.0.configure(&config.bar);
        self.notifications
            .configure(&config.notifications, &config.bar);
    }

    pub fn handle(&self, event: ShellEvent) {
        let result = match event {
            ShellEvent::WorkspacesChanged(workspaces) => {
                self.bars.update(|shown| shown.workspaces = workspaces);
                Ok(())
            }
            ShellEvent::WindowsChanged(windows) => {
                self.taskbar.change(windows);
                Ok(())
            }
            ShellEvent::AudioChanged(audio) => self.sound.report(audio),
            ShellEvent::BrightnessChanged(level) => self.brightness.report(level),
            ShellEvent::PlayersChanged(players) => self.media.change(players),
            ShellEvent::TrayChanged(items) => self.tray.change(items),
            ShellEvent::TrayMenuChanged(menu) => {
                if self.tray.is_awaited(&menu) {
                    self.close_all().and_then(|()| self.tray.open(menu))
                } else {
                    self.tray.update(menu);
                    Ok(())
                }
            }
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

    /// Open the volumes on `output`, or where the compositor chooses.
    pub fn open_sound(&self, output: Option<&str>) -> Result<()> {
        self.close_all()?;
        match self.bars.place(output, Button::Sound) {
            Some(place) => self.sound.open(place),
            None => Ok(()),
        }
    }

    /// Open the calendar on `output`.
    fn open_calendar(&self, output: Option<&str>) -> Result<()> {
        self.close_all()?;
        match self.bars.place(output, Button::Clock) {
            Some(place) => self.calendar.open(place),
            None => Ok(()),
        }
    }

    /// Open the brightness on `output`, or where the compositor chooses.
    pub fn open_brightness(&self, output: Option<&str>) -> Result<()> {
        self.close_all()?;
        match self.bars.place(output, Button::Brightness) {
            Some(place) => self.brightness.open(place),
            None => Ok(()),
        }
    }

    /// Open the power menu on `output`, or where the compositor chooses.
    pub fn open_power(&self, output: Option<&str>) -> Result<()> {
        self.close_all()?;
        self.power.open(output)
    }

    /// Open the media players on `output`, or where the compositor chooses.
    pub fn open_media(&self, output: Option<&str>) -> Result<()> {
        self.close_all()?;
        match self.bars.place(output, Button::Media) {
            Some(place) => self.media.open(place),
            None => Ok(()),
        }
    }

    /// Open the list of notifications on `output`, or where the compositor chooses.
    pub fn open_notifications(&self, output: Option<&str>) -> Result<()> {
        self.close_all()?;
        match self.bars.place(output, Button::Notifications) {
            Some(place) => self.notifications.open(place),
            None => Ok(()),
        }
    }

    /// Close whatever the bar opened; there is only one of them at a time.
    fn close_all(&self) -> Result<()> {
        self.taskbar.close_menu()?;
        self.launcher.close()?;
        self.calendar.close()?;
        self.sound.close()?;
        self.brightness.close()?;
        self.power.close()?;
        self.media.close()?;
        self.tray.close()?;
        self.notifications.close()
    }

    /// Bring the bars in line after something changed, and log what failed.
    pub fn finish(&self, result: Result<()>) {
        if let Err(error) = result {
            error!("{error:#}");
        }
        self.bars.update(|shown| {
            shown.launcher = self.launcher.opened();
            shown.tasks = self.taskbar.tasks();
            shown.task_menu = self.taskbar.menu.0.opened();
            shown.tray = self.tray.icons();
            shown.tray_menu = self.tray.menu.0.opened();
            shown.calendar = self.calendar.panel.opened();
            shown.volume = self.sound.volume();
            shown.sound = self.sound.panel.opened();
            shown.brightness = self.brightness.percent();
            shown.brightness_panel = self.brightness.panel.opened();
            shown.power = self.power.opened();
            shown.media = self.media.now_playing();
            shown.media_panel = self.media.panel.opened();
            shown.notifications = self.notifications.panel.opened();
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
        let now = Moment::now();
        self.calendar.show(now);
        self.bars.update(|shown| shown.now = Some(now));
    }

    /// Close what is open on an output that is not one of `outputs`.
    fn leave_gone(&self, outputs: &[String]) -> Result<()> {
        if self.taskbar.menu.0.opened().is_gone(outputs) {
            self.taskbar.close_menu()?;
        }
        if self.launcher.opened().is_gone(outputs) {
            self.launcher.close()?;
        }
        if self.calendar.panel.opened().is_gone(outputs) {
            self.calendar.close()?;
        }
        if self.sound.panel.opened().is_gone(outputs) {
            self.sound.close()?;
        }
        if self.brightness.panel.opened().is_gone(outputs) {
            self.brightness.close()?;
        }
        if self.power.opened().is_gone(outputs) {
            self.power.close()?;
        }
        if self.media.panel.opened().is_gone(outputs) {
            self.media.close()?;
        }
        if self.tray.menu.0.opened().is_gone(outputs) {
            self.tray.close()?;
        }
        if self.notifications.panel.opened().is_gone(outputs) {
            self.notifications.close()?;
        }
        Ok(())
    }

    /// Have the compositor do what the user wants done with windows.
    fn request(&self, request: WindowRequest) {
        let hyprland = self.hyprland.clone();
        self.services.spawn(async move {
            let done = match &request {
                WindowRequest::Focus(address) => hyprland.focus_window(address).await,
                WindowRequest::Close(addresses) => {
                    let mut done = Ok(());
                    for address in addresses {
                        done = done.and(hyprland.close_window(address).await);
                    }
                    done
                }
            };
            if let Err(error) = done {
                error!("The windows stay as they are: {error:#}");
            }
        });
    }

    /// Lock the session, once whatever is open is closed.
    pub fn lock(&self) -> Result<()> {
        self.close_all()?;
        let config = self.config_path.clone();
        self.services.spawn(async move {
            if let Err(error) = lock::lock(config).await {
                error!("{error:#}");
            }
        });
        Ok(())
    }

    fn end_session(&self, action: PowerAction) {
        let hyprland = self.hyprland.clone();
        self.services.spawn(async move {
            info!("The user chose {action:?}");
            if let Err(error) = power::perform(action, &hyprland).await {
                error!("{action:?} does not work: {error:#}");
            }
        });
    }

    /// Store a change of the configuration, and show it.
    fn change_config(&self, change: impl FnOnce(&mut DeskmatConfig)) -> Result<()> {
        // Read again: the settings may have changed it since.
        let mut config = DeskmatConfig::load(&self.config_path)?;
        change(&mut config);
        config.save_to_file(&self.config_path)?;
        self.configure(&config);
        Ok(())
    }

    fn choose_for_task(&self, entry: i32) -> Result<()> {
        let choice = self.taskbar.choose(entry);
        self.taskbar.close_menu()?;
        match choice {
            Some(Choice::Window(request)) => self.request(request),
            Some(Choice::Pinned(pinned)) => {
                self.change_config(|config| config.taskbar.pinned = pinned)?;
            }
            None => {}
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

    /// A callback of the bar on `output` that gets the name of something on
    /// it and where that is.
    fn at(self: &Rc<Self>, output: &str, work: WorkAt) -> impl Fn(SharedString, f32) + 'static {
        let run = self.runner();
        let output = output.to_string();
        move |name, middle| {
            run(
                &|shell| match shell.bars.place(Some(&output), Button::At(middle)) {
                    Some(place) => work(shell, &name, place),
                    None => Ok(()),
                },
            );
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
        state.on_sound_clicked(move || {
            run(&|shell| {
                if shell.sound.is_open() {
                    shell.sound.close()
                } else {
                    shell.open_sound(Some(&here))
                }
            });
        });
        let run = self.runner();
        let here = output.to_string();
        state.on_clock_clicked(move || {
            run(&|shell| {
                if shell.calendar.panel.is_open() {
                    shell.calendar.close()
                } else {
                    shell.open_calendar(Some(&here))
                }
            });
        });
        let run = self.runner();
        state.on_volume_stepped(move |up| run(&|shell| shell.sound.step(up)));
        let run = self.runner();
        let here = output.to_string();
        state.on_brightness_clicked(move || {
            run(&|shell| {
                if shell.brightness.is_open() {
                    shell.brightness.close()
                } else {
                    shell.open_brightness(Some(&here))
                }
            });
        });
        let run = self.runner();
        state.on_brightness_stepped(move |up| run(&|shell| shell.brightness.step(up)));
        let run = self.runner();
        let here = output.to_string();
        state.on_power_clicked(move || {
            run(&|shell| {
                if shell.power.is_open() {
                    shell.power.close()
                } else {
                    shell.open_power(Some(&here))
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
        state.on_tray_clicked(self.at(output, |shell, item, place| {
            shell.tray.press(item, place, false);
            Ok(())
        }));
        state.on_tray_menu_requested(self.at(output, |shell, item, place| {
            shell.tray.press(item, place, true);
            Ok(())
        }));
        state.on_task_menu_requested(self.at(output, |shell, key, place| {
            shell.close_all()?;
            shell.taskbar.open_menu(key, place)
        }));
        let run = self.runner();
        let here = output.to_string();
        state.on_task_clicked(move |key| {
            run(&|shell| {
                if let Some(request) = shell.taskbar.click(&key, &here) {
                    shell.request(request);
                }
                Ok(())
            });
        });
        let run = self.runner();
        state.on_task_middle_clicked(move |key| {
            run(&|shell| {
                shell.taskbar.launch(&key);
                Ok(())
            });
        });
        let run = self.runner();
        state.on_tray_middle_clicked(move |item| {
            run(&|shell| {
                shell.tray.press_secondary(&item);
                Ok(())
            });
        });
        let run = self.runner();
        state.on_tray_scrolled(move |item, x, y| {
            run(&|shell| {
                shell.tray.scroll(&item, x, y);
                Ok(())
            });
        });
        let run = self.runner();
        state.on_settings_clicked(move || run(&Shell::open_settings));
    }

    /// Connect the callbacks of the other windows, and the timers.
    fn connect(self: &Rc<Self>) {
        let menu = &self.taskbar.menu.0.window;
        let run = self.runner();
        menu.global::<PanelState>().on_resized(move || {
            run(&|shell| {
                shell.taskbar.menu.0.fit();
                Ok(())
            });
        });
        let run = self.runner();
        menu.on_chosen(move |entry| run(&|shell| shell.choose_for_task(entry)));
        let run = self.runner();
        menu.on_close_requested(move || run(&|shell| shell.taskbar.close_menu()));
        let run = self.runner();
        menu.window().on_close_requested(move || {
            run(&|shell| shell.taskbar.close_menu());
            CloseRequestResponse::KeepWindowShown
        });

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
                shell.applications.launch(&id);
                shell.launcher.close()
            });
        });
        let run = self.runner();
        launcher.on_pin_toggled(move |id| {
            run(&|shell| {
                let pinned = shell.launcher.toggled(&id);
                shell.change_config(|config| config.launcher.pinned = pinned)
            });
        });
        let run = self.runner();
        launcher.on_close_requested(move || run(&|shell| shell.launcher.close()));
        let run = self.runner();
        launcher.window().on_close_requested(move || {
            run(&|shell| shell.launcher.close());
            CloseRequestResponse::KeepWindowShown
        });

        let calendar = &self.calendar.panel.window;
        let run = self.runner();
        calendar.global::<PanelState>().on_resized(move || {
            run(&|shell| {
                shell.calendar.panel.fit();
                Ok(())
            });
        });
        let run = self.runner();
        calendar.on_close_requested(move || run(&|shell| shell.calendar.close()));
        let run = self.runner();
        calendar.window().on_close_requested(move || {
            run(&|shell| shell.calendar.close());
            CloseRequestResponse::KeepWindowShown
        });

        let sound = &self.sound.panel.window;
        let run = self.runner();
        sound.global::<PanelState>().on_resized(move || {
            run(&|shell| {
                shell.sound.panel.fit();
                Ok(())
            });
        });
        let run = self.runner();
        sound.on_volume_changed(move |kind, id, volume| {
            run(&|shell| {
                shell
                    .sound
                    .change(target(kind, id), AudioChange::Volume(volume))
            });
        });
        let run = self.runner();
        sound.on_mute_toggled(move |kind, id| {
            run(&|shell| shell.sound.toggle_item(target(kind, id)));
        });
        let run = self.runner();
        sound.on_device_chosen(move |kind, id| {
            run(&|shell| shell.sound.change(target(kind, id), AudioChange::Use));
        });
        let run = self.runner();
        sound.on_close_requested(move || run(&|shell| shell.sound.close()));
        let run = self.runner();
        sound.window().on_close_requested(move || {
            run(&|shell| shell.sound.close());
            CloseRequestResponse::KeepWindowShown
        });

        let brightness = &self.brightness.panel.window;
        let run = self.runner();
        brightness.global::<PanelState>().on_resized(move || {
            run(&|shell| {
                shell.brightness.panel.fit();
                Ok(())
            });
        });
        let run = self.runner();
        brightness.on_level_changed(move |level| {
            run(&|shell| {
                shell.brightness.set(level);
                Ok(())
            });
        });
        let run = self.runner();
        brightness.on_stepped(move |up| run(&|shell| shell.brightness.step(up)));
        let run = self.runner();
        brightness.on_close_requested(move || run(&|shell| shell.brightness.close()));
        let run = self.runner();
        brightness.window().on_close_requested(move || {
            run(&|shell| shell.brightness.close());
            CloseRequestResponse::KeepWindowShown
        });

        let power = &self.power.window;
        let run = self.runner();
        power.on_confirmed(move |choice| {
            run(&|shell| {
                shell.power.close()?;
                match action(choice) {
                    Some(action) => {
                        shell.end_session(action);
                        Ok(())
                    }
                    None => shell.lock(),
                }
            });
        });
        let run = self.runner();
        power.on_close_requested(move || run(&|shell| shell.power.close()));
        let run = self.runner();
        power.window().on_close_requested(move || {
            run(&|shell| shell.power.close());
            CloseRequestResponse::KeepWindowShown
        });

        let media = &self.media.panel.window;
        let run = self.runner();
        media.global::<PanelState>().on_resized(move || {
            run(&|shell| {
                shell.media.panel.fit();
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

        let menu = &self.tray.menu.0.window;
        let run = self.runner();
        menu.global::<PanelState>().on_resized(move || {
            run(&|shell| {
                shell.tray.menu.0.fit();
                Ok(())
            });
        });
        let run = self.runner();
        menu.on_chosen(move |id| run(&|shell| shell.tray.choose(id)));
        let run = self.runner();
        menu.on_submenu_toggled(move |id| {
            run(&|shell| {
                shell.tray.toggle_submenu(id);
                Ok(())
            });
        });
        let run = self.runner();
        menu.on_close_requested(move || run(&|shell| shell.tray.close()));
        let run = self.runner();
        menu.window().on_close_requested(move || {
            run(&|shell| shell.tray.close());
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

        let panel = &self.notifications.panel.window;
        let run = self.runner();
        panel.global::<PanelState>().on_resized(move || {
            run(&|shell| {
                shell.notifications.panel.fit();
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
