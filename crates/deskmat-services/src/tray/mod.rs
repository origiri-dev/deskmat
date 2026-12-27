//! The system tray (`StatusNotifierItem`): the icons applications have on the
//! bar, and their menus.

mod item;
mod menu;
mod watcher;

use std::time::Duration;

use anyhow::Result;
use deskmat_core::events::ShellEvent;
use deskmat_core::models::{TrayCommand, TrayItem, TrayMenu, TrayMenuEntry};
use futures_util::{StreamExt, future, stream};
use tokio::sync::mpsc;
use tokio::time::{Instant, timeout, timeout_at};
use tracing::{debug, warn};
use zbus::message::{Message, Type};
use zbus::names::{BusName, InterfaceName};
use zbus::zvariant::{DynamicType, OwnedValue, Value};
use zbus::{Connection, MatchRule, MessageStream, fdo};

use crate::properties::Properties;
use item::Description;

const ITEM: &str = "org.kde.StatusNotifierItem";
const MENU: &str = "com.canonical.dbusmenu";

/// Changes come in bursts; this long after the first, items are asked once.
const BURST: Duration = Duration::from_millis(50);
/// What takes longer does not hold up the others.
const PATIENCE: Duration = Duration::from_secs(1);
/// Signals that may wait while something is asked.
const QUEUE: usize = 1024;

/// Report the tray now and after every change, and carry out `commands`,
/// until the bus or the shell goes.
pub async fn run(
    events: mpsc::Sender<ShellEvent>,
    mut commands: mpsc::UnboundedReceiver<TrayCommand>,
) -> Result<()> {
    let connection = Connection::session().await?;
    let from = |interface| {
        MatchRule::builder()
            .msg_type(Type::Signal)
            .interface(interface)
    };
    let owner = MatchRule::builder()
        .msg_type(Type::Signal)
        .sender("org.freedesktop.DBus")?
        .member("NameOwnerChanged")?
        .arg(0, watcher::NAME)?;
    let mut streams = Vec::new();
    for rule in [
        from(ITEM)?,
        from(MENU)?,
        from(watcher::NAME)?.path(watcher::PATH)?,
        owner,
    ] {
        streams.push(MessageStream::for_match_rule(rule.build(), &connection, Some(QUEUE)).await?);
    }
    let mut signals = stream::select_all(streams);

    watcher::serve(&connection).await?;
    let name = format!("org.kde.StatusNotifierHost-{}", std::process::id());
    connection.request_name(name.as_str()).await?;

    let mut tray = Tray {
        connection,
        host: name,
        events,
        items: Vec::new(),
        menu: None,
        reported: Vec::new(),
    };
    tray.list().await?;
    loop {
        tokio::select! {
            signal = signals.next() => {
                let Some(signal) = signal else {
                    return Ok(());
                };
                let mut changes = Changes::default();
                changes.add(signal);
                let end = Instant::now() + BURST;
                while let Ok(Some(signal)) = timeout_at(end, signals.next()).await {
                    changes.add(signal);
                }
                tray.follow(changes).await?;
            }
            command = commands.recv() => {
                let Some(command) = command else {
                    return Ok(());
                };
                tray.perform(command).await?;
            }
        }
    }
}

/// What a burst of signals is about.
#[derive(Default)]
struct Changes {
    watcher_replaced: bool,
    registered: bool,
    /// Connections whose items changed.
    items: Vec<String>,
    /// Connections whose menus changed.
    menus: Vec<String>,
}

impl Changes {
    fn add(&mut self, signal: zbus::Result<Message>) {
        let Ok(signal) = signal else {
            return;
        };
        let header = signal.header();
        let Some(sender) = header.sender() else {
            return;
        };
        match header.interface().map(InterfaceName::as_str) {
            Some(ITEM) => self.items.push(sender.to_string()),
            Some(MENU) => self.menus.push(sender.to_string()),
            Some(watcher::NAME) => self.registered = true,
            _ => self.watcher_replaced = true,
        }
    }
}

struct Item {
    /// Its name on the bus and its path, in one; the item's id.
    address: String,
    /// The connection it is on.
    owner: String,
    /// `None` until it answers.
    description: Option<Description>,
}

impl Item {
    fn path(&self) -> &str {
        split(&self.address).1
    }

    fn shown(&self) -> Option<&TrayItem> {
        self.description
            .as_ref()
            .filter(|description| !description.is_passive)
            .map(|description| &description.shown)
    }
}

/// The menu the user has open.
struct OpenMenu {
    item: String,
    owner: String,
    path: String,
    reported: Option<TrayMenu>,
}

struct Tray {
    connection: Connection,
    /// The name this shell shows icons under.
    host: String,
    events: mpsc::Sender<ShellEvent>,
    items: Vec<Item>,
    menu: Option<OpenMenu>,
    reported: Vec<TrayItem>,
}

impl Tray {
    /// Get the items from whichever program is the watcher.
    async fn list(&mut self) -> Result<()> {
        let registered = call(
            &self.connection,
            watcher::NAME,
            watcher::PATH,
            watcher::NAME,
            "RegisterStatusNotifierHost",
            &self.host,
        );
        if let Err(error) = registered.await {
            debug!("The tray does not take another host: {error}");
        }
        self.update_list().await
    }

    async fn update_list(&mut self) -> Result<()> {
        let addresses = match registered(&self.connection).await {
            Ok(addresses) => addresses,
            Err(error) => {
                // It is just being replaced; there will be a signal.
                debug!("The tray does not tell its icons: {error}");
                Vec::new()
            }
        };
        let connection = &self.connection;
        let mut known = std::mem::take(&mut self.items);
        let mut items = Vec::new();
        for address in addresses {
            if let Some(index) = known.iter().position(|item| item.address == address) {
                items.push(future::Either::Left(future::ready(Some(
                    known.swap_remove(index),
                ))));
            } else {
                items.push(future::Either::Right(find(connection, address)));
            }
        }
        self.items = future::join_all(items)
            .await
            .into_iter()
            .flatten()
            .collect();
        self.report().await
    }

    async fn follow(&mut self, changes: Changes) -> Result<()> {
        if changes.watcher_replaced {
            self.list().await?;
        } else if changes.registered {
            self.update_list().await?;
        }
        if !changes.items.is_empty() {
            let connection = &self.connection;
            future::join_all(
                self.items
                    .iter_mut()
                    .filter(|item| changes.items.contains(&item.owner))
                    .map(|item| async move {
                        // One that is too busy to answer keeps its icon.
                        if let Some(description) =
                            describe(connection, &item.owner, &item.address).await
                        {
                            item.description = Some(description);
                        }
                    }),
            )
            .await;
            self.report().await?;
        }
        if let Some(menu) = &self.menu
            && changes.menus.contains(&menu.owner)
        {
            self.report_menu().await?;
        }
        Ok(())
    }

    async fn report(&mut self) -> Result<()> {
        let shown: Vec<TrayItem> = self
            .items
            .iter()
            .filter_map(|item| item.shown().cloned())
            .collect();
        if shown != self.reported {
            self.reported.clone_from(&shown);
            self.events.send(ShellEvent::TrayChanged(shown)).await?;
        }
        Ok(())
    }

    async fn perform(&mut self, command: TrayCommand) -> Result<()> {
        match command {
            TrayCommand::Activate(id) => self.activate(&id).await?,
            TrayCommand::ActivateSecondary(id) => {
                self.tell(&id, "SecondaryActivate", &(0, 0)).await;
            }
            TrayCommand::Scroll { item, x, y } => {
                for (distance, direction) in [(x, "horizontal"), (y, "vertical")] {
                    if distance != 0 {
                        self.tell(&item, "Scroll", &(distance, direction)).await;
                    }
                }
            }
            TrayCommand::OpenMenu(id) => {
                if !self.open_menu(&id).await? {
                    // It draws a menu of its own.
                    self.tell(&id, "ContextMenu", &(0, 0)).await;
                }
            }
            TrayCommand::OpenSubmenu(entry) => {
                if let Some(menu) = &self.menu {
                    about_to_show(&self.connection, menu, entry).await;
                    self.report_menu().await?;
                }
            }
            TrayCommand::Choose(entry) => {
                if let Some(menu) = &self.menu {
                    send_event(&self.connection, menu, entry, "clicked").await;
                }
            }
            TrayCommand::CloseMenu(id) => {
                // The next one may be open already.
                if let Some(menu) = self.menu.take_if(|menu| menu.item == id) {
                    send_event(&self.connection, &menu, 0, "closed").await;
                }
            }
        }
        Ok(())
    }

    fn item(&self, id: &str) -> Option<&Item> {
        self.items.iter().find(|item| item.address == id)
    }

    async fn activate(&mut self, id: &str) -> Result<()> {
        let Some(item) = self.item(id) else {
            return Ok(());
        };
        let is_menu = item
            .description
            .as_ref()
            .is_some_and(|description| description.is_menu);
        if is_menu && self.open_menu(id).await? {
            return Ok(());
        }
        let Some(item) = self.item(id) else {
            return Ok(());
        };
        let answer = call(
            &self.connection,
            &item.owner,
            item.path(),
            ITEM,
            "Activate",
            &(0, 0),
        )
        .await;
        match answer {
            Ok(_) => {}
            // Those made with libappindicator have a menu and nothing else.
            Err(error @ zbus::Error::MethodError(..)) => {
                if !self.open_menu(id).await? {
                    warn!("{id} does not do anything: {error}");
                }
            }
            Err(error) => warn!("{id} does not answer: {error}"),
        }
        Ok(())
    }

    /// Have an item do something it may not know how to.
    async fn tell<B>(&self, id: &str, method: &str, body: &B)
    where
        B: serde::Serialize + DynamicType,
    {
        let Some(item) = self.item(id) else {
            return;
        };
        let (owner, path) = (&item.owner, item.path());
        if let Err(error) = call(&self.connection, owner, path, ITEM, method, body).await {
            debug!("{id} does not take {method}: {error}");
        }
    }

    /// Whether the item has a menu.
    async fn open_menu(&mut self, id: &str) -> Result<bool> {
        let Some((owner, path)) = self.item(id).and_then(|item| {
            let menu = item.description.as_ref()?.menu.clone()?;
            Some((item.owner.clone(), menu))
        }) else {
            return Ok(false);
        };
        let menu = OpenMenu {
            item: id.to_string(),
            owner,
            path,
            reported: None,
        };
        about_to_show(&self.connection, &menu, 0).await;
        send_event(&self.connection, &menu, 0, "opened").await;
        self.menu = Some(menu);
        self.report_menu().await?;
        Ok(true)
    }

    /// Report the open menu if it changed.
    async fn report_menu(&mut self) -> Result<()> {
        let Some(menu) = &mut self.menu else {
            return Ok(());
        };
        let entries = match layout(&self.connection, menu).await {
            Ok(entries) => entries,
            Err(error) => {
                warn!("{} does not show its menu: {error}", menu.item);
                return Ok(());
            }
        };
        let now = TrayMenu {
            item: menu.item.clone(),
            entries,
        };
        if menu.reported.as_ref() != Some(&now) {
            menu.reported = Some(now.clone());
            self.events.send(ShellEvent::TrayMenuChanged(now)).await?;
        }
        Ok(())
    }
}

/// The name and the path in an address.
fn split(address: &str) -> (&str, &str) {
    address.split_at(address.find('/').unwrap_or(address.len()))
}

async fn registered(connection: &Connection) -> zbus::Result<Vec<String>> {
    let answer = call(
        connection,
        watcher::NAME,
        watcher::PATH,
        "org.freedesktop.DBus.Properties",
        "Get",
        &(watcher::NAME, "RegisteredStatusNotifierItems"),
    )
    .await?;
    let value: OwnedValue = answer.body().deserialize()?;
    let addresses = Vec::<String>::try_from(value)?;
    Ok(addresses
        .into_iter()
        .filter(|address| address.contains('/'))
        .collect())
}

/// The item at `address`; `None` if it is gone already.
async fn find(connection: &Connection, address: String) -> Option<Item> {
    let name = BusName::try_from(split(&address).0).ok()?.to_owned();
    let owner = match &name {
        BusName::Unique(name) => name.to_string(),
        BusName::WellKnown(_) => fdo::DBusProxy::new(connection)
            .await
            .ok()?
            .get_name_owner(name)
            .await
            .ok()?
            .to_string(),
    };
    Some(Item {
        description: describe(connection, &owner, &address).await,
        owner,
        address,
    })
}

async fn describe(connection: &Connection, owner: &str, address: &str) -> Option<Description> {
    let answer = call(
        connection,
        owner,
        split(address).1,
        "org.freedesktop.DBus.Properties",
        "GetAll",
        &ITEM,
    )
    .await
    .and_then(|answer| answer.body().deserialize::<Properties>());
    match answer {
        Ok(properties) => Some(item::read(address, &properties)),
        Err(error) => {
            debug!("{address} does not describe itself: {error}");
            None
        }
    }
}

async fn layout(connection: &Connection, menu: &OpenMenu) -> zbus::Result<Vec<TrayMenuEntry>> {
    // Everything below the root, with every property.
    let all = (0, -1, Vec::<&str>::new());
    let answer = call(connection, &menu.owner, &menu.path, MENU, "GetLayout", &all).await?;
    let body = answer.body();
    let (_, (_, _, children)): (u32, (i32, Properties, Vec<Value<'_>>)) = body.deserialize()?;
    Ok(menu::read(&children))
}

/// Give the application time to fill the menu below `entry`.
async fn about_to_show(connection: &Connection, menu: &OpenMenu, entry: i32) {
    let shown = call(
        connection,
        &menu.owner,
        &menu.path,
        MENU,
        "AboutToShow",
        &entry,
    );
    if let Err(error) = shown.await {
        debug!("{} does not prepare its menu: {error}", menu.item);
    }
}

async fn send_event(connection: &Connection, menu: &OpenMenu, entry: i32, event: &str) {
    let body = (entry, event, Value::from(0), 0u32);
    let sent = call(connection, &menu.owner, &menu.path, MENU, "Event", &body);
    if let Err(error) = sent.await {
        debug!("{} does not take {event}: {error}", menu.item);
    }
}

async fn call<B>(
    connection: &Connection,
    to: &str,
    path: &str,
    interface: &str,
    method: &str,
    body: &B,
) -> zbus::Result<Message>
where
    B: serde::Serialize + DynamicType,
{
    let answer = connection.call_method(Some(to), path, Some(interface), method, body);
    match timeout(PATIENCE, answer).await {
        Ok(answer) => answer,
        Err(_) => Err(zbus::Error::Failure("no answer".into())),
    }
}
