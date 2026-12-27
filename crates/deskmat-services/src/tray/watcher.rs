//! `org.kde.StatusNotifierWatcher`: where applications register their icons.
//!
//! One program on the bus is the watcher. If another shell already is, ours
//! waits in line and takes over when that one quits.

use std::iter;

use futures_util::StreamExt;
use tracing::warn;
use zbus::fdo::{self, DBusProxy, RequestNameFlags};
use zbus::message::Header;
use zbus::names::UniqueName;
use zbus::object_server::SignalEmitter;
use zbus::{Connection, interface};

pub const NAME: &str = "org.kde.StatusNotifierWatcher";
pub const PATH: &str = "/StatusNotifierWatcher";

/// Where an item's object is when it registers with a name alone.
const ITEM_PATH: &str = "/StatusNotifierItem";

#[derive(Default)]
struct Watcher {
    items: Vec<Registered>,
}

struct Registered {
    /// The name on the bus and the path, in one.
    address: String,
    /// The connection it is on.
    owner: String,
}

#[interface(name = "org.kde.StatusNotifierWatcher")]
impl Watcher {
    async fn register_status_notifier_item(
        &mut self,
        service: String,
        #[zbus(header)] header: Header<'_>,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) -> fdo::Result<()> {
        let sender = header
            .sender()
            .ok_or_else(|| fdo::Error::Failed("the caller has no name".into()))?;
        let address = address(&service, sender);
        if self.items.iter().any(|item| item.address == address) {
            return Ok(());
        }
        self.items.push(Registered {
            address: address.clone(),
            owner: sender.to_string(),
        });
        Self::status_notifier_item_registered(&emitter, &address).await?;
        self.registered_status_notifier_items_changed(&emitter)
            .await?;
        Ok(())
    }

    /// The shell is a host itself, so there is always one.
    async fn register_status_notifier_host(&self, _service: String) {}

    #[zbus(property)]
    fn registered_status_notifier_items(&self) -> Vec<String> {
        self.items.iter().map(|item| item.address.clone()).collect()
    }

    #[zbus(property)]
    fn is_status_notifier_host_registered(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn protocol_version(&self) -> i32 {
        0
    }

    #[zbus(signal)]
    async fn status_notifier_item_registered(
        emitter: &SignalEmitter<'_>,
        address: &str,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn status_notifier_item_unregistered(
        emitter: &SignalEmitter<'_>,
        address: &str,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn status_notifier_host_registered(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;
}

/// Applications register with a name, with a path on their own connection, or
/// with both.
fn address(service: &str, sender: &UniqueName<'_>) -> String {
    if service.starts_with('/') {
        format!("{sender}{service}")
    } else if service.contains('/') {
        service.to_string()
    } else {
        format!("{service}{ITEM_PATH}")
    }
}

/// Be the watcher on `connection`, now or as soon as no other program is.
pub async fn serve(connection: &Connection) -> zbus::Result<()> {
    connection
        .object_server()
        .at(PATH, Watcher::default())
        .await?;
    let mut owners = DBusProxy::new(connection)
        .await?
        .receive_name_owner_changed()
        .await?;
    // The default flags take the name from another program, or give up.
    let wait_in_line = iter::empty::<RequestNameFlags>().collect();
    connection
        .request_name_with_flags(NAME, wait_in_line)
        .await?;

    let watcher = connection
        .object_server()
        .interface::<_, Watcher>(PATH)
        .await?;
    tokio::spawn(async move {
        while let Some(change) = owners.next().await {
            let Ok(change) = change.args() else {
                continue;
            };
            let Some(gone) = change.old_owner().as_ref() else {
                continue;
            };
            // The connection ended, or the name went to another one.
            let name = change.name().as_str();
            let left: Vec<String> = {
                let mut watcher = watcher.get_mut().await;
                watcher
                    .items
                    .extract_if(.., |item| {
                        item.owner == gone.as_str()
                            && (name == item.owner || is_named(&item.address, name))
                    })
                    .map(|item| item.address)
                    .collect()
            };
            for address in left {
                let emitter = watcher.signal_emitter();
                if let Err(error) =
                    Watcher::status_notifier_item_unregistered(emitter, &address).await
                {
                    warn!("Failed to report that a tray icon is gone: {error}");
                }
            }
        }
    });
    Ok(())
}

fn is_named(address: &str, name: &str) -> bool {
    address
        .strip_prefix(name)
        .is_some_and(|path| path.starts_with('/'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_item_registers_in_any_of_the_usual_ways() {
        let sender = UniqueName::try_from(":1.5").unwrap();
        assert_eq!(address("/org/x", &sender), ":1.5/org/x");
        assert_eq!(
            address("org.x.Y-1-1", &sender),
            "org.x.Y-1-1/StatusNotifierItem"
        );
        assert_eq!(address(":1.5/a/b", &sender), ":1.5/a/b");
    }

    #[test]
    fn a_name_is_not_taken_for_a_longer_one() {
        assert!(is_named(":1.5/a", ":1.5"));
        assert!(!is_named(":1.55/a", ":1.5"));
    }
}
