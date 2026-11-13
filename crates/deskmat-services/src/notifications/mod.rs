//! Desktop notification service over D-Bus (`org.freedesktop.Notifications`).

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use anyhow::Result;
use tokio::sync::mpsc;
use tracing::info;
use zbus::interface;

use deskmat_core::events::ShellEvent;
use deskmat_core::models::{Notification, NotificationUrgency};

/// Notification server implementation exposing `org.freedesktop.Notifications`.
pub struct NotificationServer {
    tx: mpsc::Sender<ShellEvent>,
    next_id: Arc<AtomicU32>,
}

impl NotificationServer {
    pub fn new(tx: mpsc::Sender<ShellEvent>) -> Self {
        Self {
            tx,
            next_id: Arc::new(AtomicU32::new(1)),
        }
    }
}

#[interface(name = "org.freedesktop.Notifications")]
impl NotificationServer {
    async fn notify(
        &mut self,
        app_name: String,
        replaces_id: u32,
        app_icon: String,
        summary: String,
        body: String,
        _actions: Vec<String>,
        _hints: std::collections::HashMap<String, zbus::zvariant::Value<'_>>,
        expire_timeout: i32,
    ) -> u32 {
        let id = if replaces_id != 0 {
            replaces_id
        } else {
            self.next_id.fetch_add(1, Ordering::SeqCst)
        };

        let notification = Notification {
            id,
            app_name,
            app_icon: if app_icon.is_empty() {
                None
            } else {
                Some(app_icon)
            },
            summary,
            body,
            urgency: NotificationUrgency::Normal,
            actions: Vec::new(),
            timeout_millis: expire_timeout,
        };

        info!("Received notification: #{} [{}]", id, notification.summary);
        let _ = self.tx.send(ShellEvent::NotificationReceived(notification)).await;

        id
    }

    async fn close_notification(&self, id: u32) {
        let _ = self.tx.send(ShellEvent::NotificationDismissed(id)).await;
    }

    async fn get_capabilities(&self) -> Vec<String> {
        vec![
            "body".into(),
            "body-markup".into(),
            "actions".into(),
            "icon-static".into(),
        ]
    }

    async fn get_server_information(&self) -> (String, String, String, String) {
        (
            "deskmat-notifications".into(),
            "Origiri".into(),
            "0.1.0".into(),
            "1.2".into(),
        )
    }
}

/// Start the notifications D-Bus daemon and return the live connection.
///
/// Dropping the returned connection unregisters `org.freedesktop.Notifications`.
pub async fn start_notification_service(tx: mpsc::Sender<ShellEvent>) -> Result<zbus::Connection> {
    let server = NotificationServer::new(tx);
    let conn = zbus::connection::Builder::session()?
        .name("org.freedesktop.Notifications")?
        .serve_at("/org/freedesktop/Notifications", server)?
        .build()
        .await?;
    info!("Registered org.freedesktop.Notifications service");
    Ok(conn)
}
