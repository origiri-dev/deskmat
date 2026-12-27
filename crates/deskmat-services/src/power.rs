//! Sleeping, rebooting and shutting down (`org.freedesktop.login1`).

use anyhow::{Context, Result};
use deskmat_core::models::PowerAction;
use futures_util::StreamExt;
use zbus::proxy::SignalStream;
use zbus::zvariant::OwnedFd;
use zbus::{Connection, Proxy};

use crate::hyprland::HyprlandService;

const SERVICE: &str = "org.freedesktop.login1";
const PATH: &str = "/org/freedesktop/login1";
const MANAGER: &str = "org.freedesktop.login1.Manager";

pub async fn perform(action: PowerAction, hyprland: &HyprlandService) -> Result<()> {
    match action {
        PowerAction::Suspend => ask("Suspend").await,
        PowerAction::Reboot => ask("Reboot").await,
        PowerAction::ShutDown => ask("PowerOff").await,
        PowerAction::RebootToFirmware => {
            ask("SetRebootToFirmwareSetup").await?;
            ask("Reboot").await
        }
        PowerAction::LogOut => hyprland.exit().await,
    }
}

/// Every one of these takes a flag that is to be set: whether the user may be
/// asked for permission, or whether the setup is wanted.
async fn ask(method: &str) -> Result<()> {
    Connection::system()
        .await?
        .call_method(Some(SERVICE), PATH, Some(MANAGER), method, &true)
        .await
        .with_context(|| format!("{method} is refused"))?;
    Ok(())
}

/// Tells when the machine is about to sleep, and has it wait, though it does
/// not wait for long.
pub struct Sleep {
    manager: Proxy<'static>,
    signals: SignalStream<'static>,
    /// While this is open the machine waits.
    held: Option<OwnedFd>,
}

impl Sleep {
    pub async fn watch() -> Result<Self> {
        let connection = Connection::system().await?;
        let manager = Proxy::new(&connection, SERVICE, PATH, MANAGER).await?;
        let signals = manager.receive_signal("PrepareForSleep").await?;
        let mut sleep = Self {
            manager,
            signals,
            held: None,
        };
        sleep.hold().await?;
        Ok(sleep)
    }

    /// Wait until the machine is about to sleep. `false` if there is nothing
    /// to wait for any more.
    pub async fn is_coming(&mut self) -> Result<bool> {
        while let Some(signal) = self.signals.next().await {
            if signal.body().deserialize::<bool>()? {
                return Ok(true);
            }
            // It is awake again.
            self.hold().await?;
        }
        Ok(false)
    }

    /// The machine need not wait any longer.
    pub fn allow(&mut self) {
        self.held = None;
    }

    async fn hold(&mut self) -> Result<()> {
        if self.held.is_none() {
            let why = ("sleep", "deskmat", "Lock the session", "delay");
            self.held = Some(self.manager.call("Inhibit", &why).await?);
        }
        Ok(())
    }
}
