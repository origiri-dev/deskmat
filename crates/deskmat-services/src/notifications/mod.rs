//! Desktop notification service over D-Bus (`org.freedesktop.Notifications`).

mod image;
mod markup;

use std::collections::HashMap;
use std::time::Duration;

use anyhow::Result;
use tokio::sync::mpsc;
use tracing::warn;
use zbus::interface;
use zbus::object_server::SignalEmitter;
use zbus::zvariant::Value;

use deskmat_core::events::ShellEvent;
use deskmat_core::models::{Notification, NotificationAction, NotificationReply, Timeout, Urgency};

const PATH: &str = "/org/freedesktop/Notifications";

struct NotificationServer {
    events: mpsc::Sender<ShellEvent>,
    last_id: u32,
}

#[interface(name = "org.freedesktop.Notifications")]
impl NotificationServer {
    #[allow(clippy::too_many_arguments)]
    async fn notify(
        &mut self,
        app_name: String,
        replaces_id: u32,
        app_icon: String,
        summary: String,
        body: String,
        actions: Vec<String>,
        hints: HashMap<String, Value<'_>>,
        expire_timeout: i32,
    ) -> u32 {
        let id = if replaces_id != 0 {
            replaces_id
        } else {
            self.last_id = self.last_id.wrapping_add(1).max(1);
            self.last_id
        };
        let notification = Notification {
            id,
            app_name,
            image: image::from_hints(&hints, &app_icon),
            summary: markup::plain(&summary),
            body: markup::plain(&body),
            urgency: match hints.get("urgency") {
                Some(Value::U8(0)) => Urgency::Low,
                Some(Value::U8(2)) => Urgency::Critical,
                _ => Urgency::Normal,
            },
            actions: actions
                .as_chunks()
                .0
                .iter()
                .map(|[key, label]| NotificationAction {
                    key: key.clone(),
                    label: label.clone(),
                })
                .collect(),
            timeout: match expire_timeout {
                0 => Timeout::Never,
                millis if millis > 0 => Timeout::After(Duration::from_millis(millis as u64)),
                _ => Timeout::Default,
            },
            transient: flag(&hints, "transient"),
            resident: flag(&hints, "resident"),
        };
        self.send(ShellEvent::NotificationReceived(notification))
            .await;
        id
    }

    async fn close_notification(&self, id: u32) {
        self.send(ShellEvent::NotificationWithdrawn(id)).await;
    }

    async fn get_capabilities(&self) -> Vec<String> {
        ["actions", "body", "icon-static", "persistence"]
            .map(String::from)
            .to_vec()
    }

    async fn get_server_information(&self) -> (String, String, String, String) {
        (
            "deskmat".into(),
            "Origiri".into(),
            env!("CARGO_PKG_VERSION").into(),
            "1.2".into(),
        )
    }

    #[zbus(signal)]
    async fn notification_closed(
        emitter: &SignalEmitter<'_>,
        id: u32,
        reason: u32,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn action_invoked(emitter: &SignalEmitter<'_>, id: u32, key: &str) -> zbus::Result<()>;
}

impl NotificationServer {
    async fn send(&self, event: ShellEvent) {
        if self.events.send(event).await.is_err() {
            warn!("The shell no longer takes notifications");
        }
    }
}

fn flag(hints: &HashMap<String, Value<'_>>, name: &str) -> bool {
    match hints.get(name) {
        Some(Value::Bool(set)) => *set,
        // Some applications send a number.
        Some(Value::I32(number)) => *number != 0,
        Some(Value::U8(number)) => *number != 0,
        _ => false,
    }
}

/// Take notifications from applications and carry the shell's `replies` back,
/// for as long as the shell sends any.
pub async fn run(
    events: mpsc::Sender<ShellEvent>,
    mut replies: mpsc::UnboundedReceiver<NotificationReply>,
) -> Result<()> {
    let server = NotificationServer { events, last_id: 0 };
    let connection = zbus::connection::Builder::session()?
        .serve_at(PATH, server)?
        .name("org.freedesktop.Notifications")?
        .build()
        .await?;
    let emitter = SignalEmitter::new(&connection, PATH)?;
    while let Some(reply) = replies.recv().await {
        let sent = match &reply {
            NotificationReply::ActionInvoked { id, key } => {
                NotificationServer::action_invoked(&emitter, *id, key).await
            }
            NotificationReply::Closed { id, reason } => {
                NotificationServer::notification_closed(&emitter, *id, *reason as u32).await
            }
        };
        if let Err(error) = sent {
            warn!("Failed to answer a notification: {error}");
        }
    }
    Ok(())
}
