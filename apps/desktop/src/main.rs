//! `deskmat`: the origiri desktop shell for Hyprland.

mod applications;
mod audio;
mod bars;
mod brightness;
mod clock;
mod display;
mod ipc;
mod launcher;
mod lock;
mod media;
mod menu;
mod notifications;
mod panel;
mod pictures;
mod power;
mod programs;
mod settings;
mod shell;
mod taskbar;
mod tray;

use std::path::PathBuf;
use std::time::Duration;

use anyhow::{Context, Result};
use clap::Parser;
use deskmat_core::config::DeskmatConfig;
use deskmat_platform::ShellRuntime;
use deskmat_services::hyprland::HyprlandService;
use deskmat_services::{
    audio as audio_service, brightness as brightness_service, media as media_service,
    notifications as notification_service, system, tray as tray_service,
};
use tokio::sync::mpsc;
use tracing::{Level, info, warn};

use crate::shell::{Services, Shell};

/// How often the bar's readings are taken.
const TELEMETRY_INTERVAL: Duration = Duration::from_secs(2);

/// Command line arguments for `deskmat`.
#[derive(Parser, Debug)]
#[command(
    name = "deskmat",
    about = "The origiri desktop shell for Hyprland",
    version
)]
struct Args {
    /// Custom path to configuration file
    #[arg(short, long, value_name = "FILE")]
    config: Option<PathBuf>,

    /// Log in detail
    #[arg(short, long)]
    verbose: bool,
}

fn main() -> Result<()> {
    let args = Args::parse();
    let level = if args.verbose {
        Level::DEBUG
    } else {
        Level::INFO
    };
    tracing_subscriber::fmt().with_max_level(level).init();

    let config_path = args
        .config
        .or_else(DeskmatConfig::default_config_path)
        .context("There is no home directory to read the configuration from")?;
    let config = DeskmatConfig::load(&config_path)?;

    let mut runtime = ShellRuntime::new()?;
    let services = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?;
    let (events, mut received) = mpsc::channel(64);
    let (replies, answers) = mpsc::unbounded_channel();
    let (players, player_commands) = mpsc::unbounded_channel();
    let (audio, audio_commands) = mpsc::unbounded_channel();
    let (tray, tray_commands) = mpsc::unbounded_channel();

    let (brightness, brightness_commands) = mpsc::unbounded_channel();

    services.spawn(lock::run(config_path.clone()));
    let _shell = Shell::start(
        &mut runtime,
        config_path,
        config,
        Services {
            runtime: services.handle().clone(),
            replies,
            players,
            audio,
            tray,
            brightness,
        },
    )?;

    services.spawn(async move {
        while let Some(event) = received.recv().await {
            shell::on_ui(move |shell| shell.handle(event));
        }
    });
    brightness_service::start(events.clone(), brightness_commands)?;
    services.spawn(audio_service::run(events.clone(), audio_commands));
    services.spawn(system::run(events.clone(), TELEMETRY_INTERVAL));
    services.spawn({
        let events = events.clone();
        async move {
            if let Err(error) = HyprlandService::new().run(events).await {
                warn!("Workspaces and windows are not followed: {error:#}");
            }
        }
    });
    services.spawn({
        let events = events.clone();
        async move {
            if let Err(error) = media_service::run(events, player_commands).await {
                warn!("Media players are not followed: {error:#}");
            }
        }
    });
    services.spawn({
        let events = events.clone();
        async move {
            if let Err(error) = tray_service::run(events, tray_commands).await {
                warn!("The tray is not followed: {error:#}");
            }
        }
    });
    services.spawn(async move {
        // Another notification daemon may be running.
        if let Err(error) = notification_service::run(events, answers).await {
            warn!("Notifications are not received: {error:#}");
        }
    });
    services.spawn(ipc::serve());

    info!("deskmat is running");
    runtime.run()
}
