//! MPRIS2 media player client service.

use anyhow::Result;
use tokio::sync::mpsc;
use tracing::debug;
use zbus::Connection;

use deskmat_core::events::ShellEvent;
use deskmat_core::models::MprisPlayer;

/// Service managing MPRIS media players.
pub struct MprisService {
    tx: mpsc::Sender<ShellEvent>,
}

impl MprisService {
    pub fn new(tx: mpsc::Sender<ShellEvent>) -> Self {
        Self { tx }
    }

    /// Discover available MPRIS players on the session bus.
    pub async fn discover_players(&self) -> Result<Vec<String>> {
        let conn = Connection::session().await?;
        let dbus_proxy = zbus::fdo::DBusProxy::new(&conn).await?;
        let names = dbus_proxy.list_names().await?;

        let mpris_players: Vec<String> = names
            .into_iter()
            .filter(|n| n.starts_with("org.mpris.MediaPlayer2."))
            .map(|n| n.to_string())
            .collect();

        debug!("Discovered MPRIS players: {:?}", mpris_players);
        Ok(mpris_players)
    }

    /// Emit an updated player status event.
    pub async fn emit_player_update(&self, player: MprisPlayer) -> Result<()> {
        self.tx.send(ShellEvent::MprisUpdated(player)).await?;
        Ok(())
    }
}
