//! `deskmatctl`: CLI client for controlling the running `deskmat` shell over IPC.

use std::path::PathBuf;

use anyhow::Result;
use clap::{Parser, Subcommand};
use deskmat_ipc::{IpcCommand, IpcResponse, default_socket_path, send_command};

#[derive(Parser, Debug)]
#[command(
    name = "deskmatctl",
    about = "Control the running deskmat desktop shell over local IPC",
    version
)]
struct Args {
    /// Override the IPC socket path
    #[arg(long, value_name = "PATH")]
    socket: Option<PathBuf>,

    #[command(subcommand)]
    command: CliCommand,
}

#[derive(Subcommand, Debug)]
enum CliCommand {
    /// Check whether the deskmat daemon is responding
    Ping,
    /// Print current shell status
    Status,
    /// Control the application launcher overlay
    Launcher {
        #[command(subcommand)]
        action: LauncherAction,
    },
    /// Control the volume
    Volume {
        #[command(subcommand)]
        action: VolumeAction,
    },
    /// Control the brightness of the monitors
    Brightness {
        #[command(subcommand)]
        action: BrightnessAction,
    },
    /// Show or hide the menu that ends the session
    Power,
    /// Lock the session
    Lock,
    /// Control the media player in use
    Media {
        #[command(subcommand)]
        action: MediaAction,
    },
    /// Manage desktop notifications
    Notifications {
        #[command(subcommand)]
        action: NotificationsAction,
    },
    /// Reload deskmat configuration
    Reload,
    /// Open the settings application
    Settings,
}

#[derive(Subcommand, Debug)]
enum LauncherAction {
    Toggle,
    Open,
    Close,
}

#[derive(Subcommand, Debug)]
enum VolumeAction {
    /// Show or hide the volumes
    Panel,
    Up,
    Down,
    /// Mute the sound, or have it back
    Mute,
    /// Mute the microphone, or have it back
    MuteMicrophone,
}

#[derive(Subcommand, Debug)]
enum BrightnessAction {
    /// Show or hide the slider
    Panel,
    Up,
    Down,
}

#[derive(Subcommand, Debug)]
enum MediaAction {
    /// Show or hide the media players
    Panel,
    PlayPause,
    Next,
    Previous,
}

#[derive(Subcommand, Debug)]
enum NotificationsAction {
    /// Show or hide the list of notifications
    Toggle,
    /// Dismiss every notification
    Clear,
}

fn to_ipc_command(cmd: CliCommand) -> IpcCommand {
    match cmd {
        CliCommand::Ping => IpcCommand::Ping,
        CliCommand::Status => IpcCommand::Status,
        CliCommand::Launcher { action } => match action {
            LauncherAction::Toggle => IpcCommand::LauncherToggle,
            LauncherAction::Open => IpcCommand::LauncherOpen,
            LauncherAction::Close => IpcCommand::LauncherClose,
        },
        CliCommand::Volume { action } => match action {
            VolumeAction::Panel => IpcCommand::VolumePanelToggle,
            VolumeAction::Up => IpcCommand::VolumeUp,
            VolumeAction::Down => IpcCommand::VolumeDown,
            VolumeAction::Mute => IpcCommand::VolumeMute,
            VolumeAction::MuteMicrophone => IpcCommand::MicrophoneMute,
        },
        CliCommand::Brightness { action } => match action {
            BrightnessAction::Panel => IpcCommand::BrightnessPanelToggle,
            BrightnessAction::Up => IpcCommand::BrightnessUp,
            BrightnessAction::Down => IpcCommand::BrightnessDown,
        },
        CliCommand::Power => IpcCommand::PowerMenuToggle,
        CliCommand::Lock => IpcCommand::Lock,
        CliCommand::Media { action } => match action {
            MediaAction::Panel => IpcCommand::MediaPanelToggle,
            MediaAction::PlayPause => IpcCommand::MediaPlayPause,
            MediaAction::Next => IpcCommand::MediaNext,
            MediaAction::Previous => IpcCommand::MediaPrevious,
        },
        CliCommand::Notifications { action } => match action {
            NotificationsAction::Toggle => IpcCommand::NotificationsToggle,
            NotificationsAction::Clear => IpcCommand::NotificationsClear,
        },
        CliCommand::Reload => IpcCommand::ReloadConfig,
        CliCommand::Settings => IpcCommand::OpenSettings,
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    let args = Args::parse();
    let socket = args.socket.unwrap_or_else(default_socket_path);
    let response = send_command(&socket, &to_ipc_command(args.command)).await?;

    match response {
        IpcResponse::Ok { message } => {
            println!("{message}");
        }
        IpcResponse::ShellStatus {
            launcher_open,
            notification_count,
            app_count,
        } => {
            println!("launcher_open: {launcher_open}");
            println!("notifications: {notification_count}");
            println!("apps: {app_count}");
        }
        IpcResponse::Error { message } => {
            eprintln!("error: {message}");
            std::process::exit(1);
        }
    }

    Ok(())
}
