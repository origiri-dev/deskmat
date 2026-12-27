//! Answers `deskmatctl` and other programs on the local socket.

use anyhow::anyhow;
use deskmat_core::models::PlayerAction;
use deskmat_ipc::{IpcCommand, IpcResponse, bind_listener, default_socket_path};
use tracing::{info, warn};

use crate::shell::{Shell, on_ui};

pub async fn serve() {
    let path = default_socket_path();
    match bind_listener(&path) {
        Ok(listener) => {
            info!("Listening at {}", path.display());
            deskmat_ipc::serve(listener, answer).await;
        }
        Err(error) => warn!("deskmatctl will not reach the shell: {error:#}"),
    }
}

async fn answer(command: IpcCommand) -> IpcResponse {
    on_ui(move |shell| run(shell, &command))
        .await
        .unwrap_or_else(|_| IpcResponse::Error {
            message: "The shell is shutting down".into(),
        })
}

fn run(shell: &Shell, command: &IpcCommand) -> IpcResponse {
    let now = |result, open| (result, if open { "opened" } else { "closed" });
    let player = |action| {
        if shell.media.command(0, action) {
            (Ok(()), "done")
        } else {
            (Err(anyhow!("Nothing is playing")), "")
        }
    };
    let (result, message) = match command {
        IpcCommand::Ping => (Ok(()), "pong"),
        IpcCommand::Status => {
            return IpcResponse::ShellStatus {
                launcher_open: shell.launcher.is_open(),
                notification_count: shell.notifications.count(),
                app_count: shell.launcher.app_count(),
            };
        }
        IpcCommand::LauncherToggle if shell.launcher.is_open() => {
            now(shell.launcher.close(), false)
        }
        IpcCommand::LauncherToggle | IpcCommand::LauncherOpen => {
            now(shell.open_launcher(None), true)
        }
        IpcCommand::LauncherClose => now(shell.launcher.close(), false),
        IpcCommand::MediaPanelToggle if shell.media.is_open() => now(shell.media.close(), false),
        IpcCommand::MediaPanelToggle => {
            // It stays closed while there is nothing to control.
            let result = shell.open_media(None);
            now(result, shell.media.is_open())
        }
        IpcCommand::MediaPlayPause => player(PlayerAction::Toggle),
        IpcCommand::MediaNext => player(PlayerAction::Next),
        IpcCommand::MediaPrevious => player(PlayerAction::Previous),
        IpcCommand::NotificationsToggle if shell.notifications.is_open() => {
            now(shell.notifications.close(), false)
        }
        IpcCommand::NotificationsToggle => now(shell.open_notifications(None), true),
        IpcCommand::NotificationsClear => (shell.notifications.dismiss_all(), "cleared"),
        IpcCommand::ReloadConfig => (shell.reload(), "configuration reloaded"),
        IpcCommand::OpenSettings => (shell.open_settings(), "settings opened"),
    };
    // The bars show what is open.
    shell.finish(Ok(()));
    match result {
        Ok(()) => IpcResponse::Ok {
            message: message.into(),
        },
        Err(error) => IpcResponse::Error {
            message: format!("{error:#}"),
        },
    }
}
