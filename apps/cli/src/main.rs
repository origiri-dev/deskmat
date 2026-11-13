//! `deskmatctl`: CLI client for controlling the running `deskmat` shell over IPC.

use std::path::PathBuf;

use anyhow::Result;
use clap::{Parser, Subcommand};
use deskmat_ipc::{default_socket_path, send_command, IpcCommand, IpcResponse};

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
enum NotificationsAction {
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
        CliCommand::Notifications { action } => match action {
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
