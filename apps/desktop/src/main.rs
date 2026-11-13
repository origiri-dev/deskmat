//! `deskmat`: Modern Wayland desktop shell daemon for Hyprland.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{
    atomic::Ordering,
    Arc, Mutex,
};
use std::time::Duration;

use anyhow::Result;
use clap::Parser;
use deskmat_core::config::DeskmatConfig;
use deskmat_core::events::ShellEvent;
use deskmat_core::models::{Notification, Workspace};
use deskmat_ipc::{bind_listener, default_socket_path, serve, IpcCommand, IpcResponse};
use deskmat_platform::{LayerShellRuntime, OverlaySurfaceConfig};
use deskmat_services::apps::{filter_applications, scan_applications, DesktopApp};
use deskmat_services::hyprland::HyprlandService;
use deskmat_services::notifications::start_notification_service;
use deskmat_ui::{to_slint_workspaces, AppEntryItem, LauncherWindow, MainBar};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};
use tracing::{error, info, warn, Level};
use tracing_subscriber::FmtSubscriber;

/// Command line arguments for `deskmat`.
#[derive(Parser, Debug)]
#[command(
    name = "deskmat",
    about = "Modern, elegant Wayland desktop shell for Hyprland",
    version
)]
struct Args {
    /// Custom path to configuration file
    #[arg(short, long, value_name = "FILE")]
    config: Option<PathBuf>,

    /// Run in foreground with verbose debug logging
    #[arg(short, long)]
    verbose: bool,
}

fn push_notifications(bar: &MainBar, queue: &VecDeque<Notification>) {
    bar.set_notification_count(queue.len() as i32);
    let latest = queue
        .back()
        .map(|n| n.summary.as_str())
        .unwrap_or_default();
    bar.set_latest_notification(latest.into());
}

fn to_app_items(apps: &[&DesktopApp], limit: usize) -> ModelRc<AppEntryItem> {
    let items: Vec<AppEntryItem> = apps
        .iter()
        .take(limit)
        .map(|app| AppEntryItem {
            id: SharedString::from(&app.id),
            name: SharedString::from(&app.name),
            comment: SharedString::from(app.comment.as_deref().unwrap_or("")),
        })
        .collect();
    ModelRc::new(VecModel::from(items))
}

fn main() -> Result<()> {
    let args = Args::parse();

    let log_level = if args.verbose {
        Level::DEBUG
    } else {
        Level::INFO
    };

    let subscriber = FmtSubscriber::builder()
        .with_max_level(log_level)
        .finish();
    tracing::subscriber::set_global_default(subscriber)
        .expect("Failed to set tracing subscriber");

    info!("Starting deskmat desktop shell daemon...");

    let config = if let Some(path) = args.config {
        DeskmatConfig::load_from_file(path)?
    } else {
        DeskmatConfig::load_or_default()
    };
    info!("Shell bar configured at position: {:?}", config.bar.position);

    let tokio_runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;

    let mut runtime = LayerShellRuntime::new(&config.bar)?;
    let main_bar = MainBar::new()?;
    main_bar.set_bar_height(config.bar.height as f32);

    // Register secondary overlay surface for the standalone launcher window.
    let launcher_visible = runtime.add_overlay_surface(
        &OverlaySurfaceConfig {
            namespace: "deskmat-launcher".into(),
            width: 420,
            height: 360,
            margin_top: config.bar.height as i32 + config.bar.margin_top + 8,
            margin_left: 16,
        },
        false,
    )?;
    let launcher_window = LauncherWindow::new()?;

    // Apply OS theme via origiri-theme and watch for live appearance changes.
    deskmat_ui::theme::apply_system(&main_bar);
    let _theme_watch = deskmat_ui::theme::follow_system(&main_bar);

    // Scan installed XDG desktop applications once at startup for the launcher.
    let installed_apps = Arc::new(scan_applications());
    info!("Discovered {} desktop applications", installed_apps.len());
    let all_refs: Vec<&DesktopApp> = installed_apps.iter().collect();
    launcher_window.set_apps(to_app_items(&all_refs, 10));
    main_bar.set_launcher_apps(to_app_items(&all_refs, 8));

    let hyprland = Arc::new(HyprlandService::new());

    // Query initial Hyprland state
    let h_init = hyprland.clone();
    let initial_workspaces = tokio_runtime.block_on(async {
        h_init.query_workspaces().await.unwrap_or_else(|_| {
            (1..=5)
                .map(|id| Workspace::new(id, id.to_string(), ""))
                .collect()
        })
    });
    main_bar.set_workspaces(to_slint_workspaces(&initial_workspaces));

    let h_init_win = hyprland.clone();
    if let Ok(Some(win)) = tokio_runtime.block_on(async { h_init_win.query_active_window().await })
    {
        main_bar.set_active_window_title(win.title.into());
        main_bar.set_active_window_class(win.class.into());
    }

    // Set initial clock time
    let now =
        time::OffsetDateTime::now_local().unwrap_or_else(|_| time::OffsetDateTime::now_utc());
    main_bar.set_current_time(format!("{:02}:{:02}", now.hour(), now.minute()).into());
    main_bar.set_current_date(format!("{} {}", now.month(), now.day()).into());

    // Shared notification queue
    let notifications: Arc<Mutex<VecDeque<Notification>>> = Arc::new(Mutex::new(VecDeque::new()));

    // Wire MainBar UI callbacks
    let h_click = hyprland.clone();
    main_bar.on_workspace_clicked(move |id| {
        let h = h_click.clone();
        tokio::spawn(async move {
            if let Err(e) = h.switch_workspace(id).await {
                error!("Failed to switch workspace: {e}");
            }
        });
    });

    let vis_toggle = launcher_visible.clone();
    let bar_weak_launcher = main_bar.as_weak();
    main_bar.on_launcher_clicked(move || {
        let next = !vis_toggle.load(Ordering::Relaxed);
        vis_toggle.store(next, Ordering::Relaxed);
        if let Some(bar) = bar_weak_launcher.upgrade() {
            bar.set_launcher_open(next);
        }
    });

    let apps_for_search = installed_apps.clone();
    let launcher_weak_search = launcher_window.as_weak();
    launcher_window.on_search_changed(move |query| {
        let filtered = filter_applications(&apps_for_search, query.as_str());
        if let Some(win) = launcher_weak_search.upgrade() {
            win.set_apps(to_app_items(&filtered, 10));
        }
    });

    let apps_for_launch = installed_apps.clone();
    let vis_launch = launcher_visible.clone();
    let bar_weak_app = main_bar.as_weak();
    let launch_handler = {
        let apps = apps_for_launch.clone();
        let vis = vis_launch.clone();
        let bar_weak = bar_weak_app.clone();
        move |app_id: SharedString| {
            let id = app_id.as_str();
            if let Some(app) = apps.iter().find(|a| a.id == id) {
                if let Err(e) = app.launch() {
                    error!("Failed to launch '{}': {e}", app.name);
                } else {
                    info!("Launched '{}'", app.name);
                }
            }
            vis.store(false, Ordering::Relaxed);
            if let Some(bar) = bar_weak.upgrade() {
                bar.set_launcher_open(false);
            }
        }
    };
    launcher_window.on_app_clicked(launch_handler.clone());
    main_bar.on_app_clicked(launch_handler);

    let apps_for_submit = installed_apps.clone();
    let launcher_weak_submit = launcher_window.as_weak();
    let vis_submit = launcher_visible.clone();
    let bar_weak_submit = main_bar.as_weak();
    launcher_window.on_submit_requested(move || {
        let query = launcher_weak_submit
            .upgrade()
            .map(|w| w.get_query().to_string())
            .unwrap_or_default();
        if let Some(app) = filter_applications(&apps_for_submit, &query).first() {
            if let Err(e) = app.launch() {
                error!("Failed to launch '{}': {e}", app.name);
            } else {
                info!("Launched '{}'", app.name);
            }
        }
        vis_submit.store(false, Ordering::Relaxed);
        if let Some(bar) = bar_weak_submit.upgrade() {
            bar.set_launcher_open(false);
        }
    });

    let vis_close = launcher_visible.clone();
    let bar_weak_close = main_bar.as_weak();
    launcher_window.on_close_requested(move || {
        vis_close.store(false, Ordering::Relaxed);
        if let Some(bar) = bar_weak_close.upgrade() {
            bar.set_launcher_open(false);
        }
    });

    let notif_clear = notifications.clone();
    let bar_weak_notif_clear = main_bar.as_weak();
    main_bar.on_notifications_clicked(move || {
        if let Ok(mut queue) = notif_clear.lock() {
            queue.clear();
        }
        if let Some(bar) = bar_weak_notif_clear.upgrade() {
            bar.set_notification_count(0);
            bar.set_latest_notification("".into());
        }
    });

    // Shared shell event bus
    let (event_tx, mut event_rx) = tokio::sync::mpsc::channel(64);

    // Spawn Hyprland event listener
    let h_listener = hyprland.clone();
    let hypr_tx = event_tx.clone();
    tokio_runtime.spawn(async move {
        if let Err(e) = h_listener.start_event_listener(hypr_tx).await {
            warn!("Hyprland event listener terminated: {e}");
        }
    });

    // Spawn local Unix socket IPC server for `deskmatctl`, `deskmat-settings`, `chlo`, and `omniput`.
    let ipc_socket_path = default_socket_path();
    let ipc_vis = launcher_visible.clone();
    let ipc_notif = notifications.clone();
    let ipc_app_count = installed_apps.len();
    let ipc_bar_weak = main_bar.as_weak();
    let ipc_tx = event_tx.clone();
    let _tokio_guard = tokio_runtime.enter();
    match bind_listener(&ipc_socket_path) {
        Ok(listener) => {
            info!("IPC listening at {}", ipc_socket_path.display());
            tokio_runtime.spawn(serve(listener, move |cmd| match cmd {
                IpcCommand::Ping => IpcResponse::Ok {
                    message: "pong".into(),
                },
                IpcCommand::Status => {
                    let notification_count = ipc_notif
                        .lock()
                        .map(|q| q.len())
                        .unwrap_or(0);
                    IpcResponse::ShellStatus {
                        launcher_open: ipc_vis.load(Ordering::Relaxed),
                        notification_count,
                        app_count: ipc_app_count,
                    }
                }
                IpcCommand::LauncherToggle => {
                    let next = !ipc_vis.load(Ordering::Relaxed);
                    ipc_vis.store(next, Ordering::Relaxed);
                    let weak = ipc_bar_weak.clone();
                    let _ = slint::invoke_from_event_loop(move || {
                        if let Some(bar) = weak.upgrade() {
                            bar.set_launcher_open(next);
                        }
                    });
                    IpcResponse::Ok {
                        message: if next { "launcher opened" } else { "launcher closed" }.into(),
                    }
                }
                IpcCommand::LauncherOpen => {
                    ipc_vis.store(true, Ordering::Relaxed);
                    let weak = ipc_bar_weak.clone();
                    let _ = slint::invoke_from_event_loop(move || {
                        if let Some(bar) = weak.upgrade() {
                            bar.set_launcher_open(true);
                        }
                    });
                    IpcResponse::Ok {
                        message: "launcher opened".into(),
                    }
                }
                IpcCommand::LauncherClose => {
                    ipc_vis.store(false, Ordering::Relaxed);
                    let weak = ipc_bar_weak.clone();
                    let _ = slint::invoke_from_event_loop(move || {
                        if let Some(bar) = weak.upgrade() {
                            bar.set_launcher_open(false);
                        }
                    });
                    IpcResponse::Ok {
                        message: "launcher closed".into(),
                    }
                }
                IpcCommand::NotificationsClear => {
                    if let Ok(mut queue) = ipc_notif.lock() {
                        queue.clear();
                    }
                    let weak = ipc_bar_weak.clone();
                    let _ = slint::invoke_from_event_loop(move || {
                        if let Some(bar) = weak.upgrade() {
                            bar.set_notification_count(0);
                            bar.set_latest_notification("".into());
                        }
                    });
                    IpcResponse::Ok {
                        message: "notifications cleared".into(),
                    }
                }
                IpcCommand::ReloadConfig => {
                    let _ = ipc_tx.try_send(ShellEvent::ReloadConfig);
                    IpcResponse::Ok {
                        message: "reload requested".into(),
                    }
                }
                IpcCommand::OpenSettings => {
                    match std::process::Command::new("deskmat-settings").spawn() {
                        Ok(_) => IpcResponse::Ok {
                            message: "settings launched".into(),
                        },
                        Err(e) => IpcResponse::Error {
                            message: format!("Failed to launch deskmat-settings: {e}"),
                        },
                    }
                }
            }));
        }
        Err(e) => {
            warn!("IPC server unavailable: {e}");
        }
    }

    // Spawn D-Bus notification server (non-fatal if another daemon already owns the name)
    let notif_tx = event_tx.clone();
    tokio_runtime.spawn(async move {
        match start_notification_service(notif_tx).await {
            Ok(_conn) => {
                // Keep the session bus connection alive for the lifetime of the daemon.
                std::future::pending::<()>().await;
            }
            Err(e) => {
                warn!("Notification service unavailable: {e}");
            }
        }
    });

    // Handle shell events and update UI via thread-safe invoke_from_event_loop
    let bar_weak_events = main_bar.as_weak();
    let h_query = hyprland.clone();
    let notif_events = notifications.clone();
    tokio_runtime.spawn(async move {
        while let Some(event) = event_rx.recv().await {
            match event {
                ShellEvent::WorkspaceChanged { active_id, .. } => {
                    let list = h_query.query_workspaces().await.unwrap_or_else(|_| {
                        (1..=5)
                            .map(|id| Workspace::new(id, id.to_string(), ""))
                            .collect()
                    });
                    let mut updated = list;
                    for ws in &mut updated {
                        ws.is_active = ws.id == active_id;
                    }
                    let bar_weak = bar_weak_events.clone();
                    let _ = slint::invoke_from_event_loop(move || {
                        if let Some(bar) = bar_weak.upgrade() {
                            bar.set_workspaces(to_slint_workspaces(&updated));
                        }
                    });
                }
                ShellEvent::ActiveWindowChanged(win_opt) => {
                    let bar_weak = bar_weak_events.clone();
                    let _ = slint::invoke_from_event_loop(move || {
                        if let Some(bar) = bar_weak.upgrade() {
                            if let Some(win) = win_opt {
                                bar.set_active_window_title(win.title.into());
                                bar.set_active_window_class(win.class.into());
                            } else {
                                bar.set_active_window_title("Hyprland".into());
                                bar.set_active_window_class("".into());
                            }
                        }
                    });
                }
                ShellEvent::NotificationReceived(notification) => {
                    let snapshot = {
                        let mut queue = notif_events.lock().unwrap_or_else(|e| e.into_inner());
                        if let Some(existing) = queue.iter_mut().find(|n| n.id == notification.id) {
                            *existing = notification;
                        } else {
                            queue.push_back(notification);
                            while queue.len() > 20 {
                                queue.pop_front();
                            }
                        }
                        queue.clone()
                    };
                    let bar_weak = bar_weak_events.clone();
                    let _ = slint::invoke_from_event_loop(move || {
                        if let Some(bar) = bar_weak.upgrade() {
                            push_notifications(&bar, &snapshot);
                        }
                    });
                }
                ShellEvent::NotificationDismissed(id) => {
                    let snapshot = {
                        let mut queue = notif_events.lock().unwrap_or_else(|e| e.into_inner());
                        queue.retain(|n| n.id != id);
                        queue.clone()
                    };
                    let bar_weak = bar_weak_events.clone();
                    let _ = slint::invoke_from_event_loop(move || {
                        if let Some(bar) = bar_weak.upgrade() {
                            push_notifications(&bar, &snapshot);
                        }
                    });
                }
                _ => {}
            }
        }
    });

    // Spawn periodic telemetry ticker (1 sec interval)
    let bar_weak_telemetry = main_bar.as_weak();
    tokio_runtime.spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(1));
        loop {
            interval.tick().await;

            let now = time::OffsetDateTime::now_local()
                .unwrap_or_else(|_| time::OffsetDateTime::now_utc());
            let time_str = format!("{:02}:{:02}", now.hour(), now.minute());
            let date_str = format!("{} {}", now.month(), now.day());

            let battery_str = deskmat_services::system::read_battery_status()
                .map(|b| format!("{:.0}%", b.percentage))
                .unwrap_or_else(|_| "100%".into());

            let mem_str = deskmat_services::system::read_memory_status()
                .map(|m| format!("{:.0}%", m.usage_percentage))
                .unwrap_or_else(|_| "0%".into());

            let cpu_str = deskmat_services::system::read_cpu_status()
                .map(|c| format!("{:.0}%", c.total_usage_percentage))
                .unwrap_or_else(|_| "0%".into());

            let bar_weak = bar_weak_telemetry.clone();
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(bar) = bar_weak.upgrade() {
                    bar.set_current_time(time_str.into());
                    bar.set_current_date(date_str.into());
                    bar.set_battery_text(battery_str.into());
                    bar.set_memory_text(mem_str.into());
                    bar.set_cpu_text(cpu_str.into());
                }
            });
        }
    });

    main_bar.show()?;
    launcher_window.show()?;
    info!("deskmat desktop shell running on Wayland");

    runtime.run()?;

    info!("deskmat shut down cleanly.");
    Ok(())
}
