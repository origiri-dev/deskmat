//! Notifications on screen: the popups, and the list opened from the bar.

mod center;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use anyhow::Result;
use deskmat_core::config::{BarPosition, NotificationConfig, NotificationPosition};
use deskmat_core::models::{DEFAULT_ACTION, Notification, NotificationReply, Urgency};
use deskmat_platform::{Anchor, Surface, Windows};
use deskmat_ui::{NotificationActionItem, NotificationItem, NotificationPanel, NotificationPopups};
use slint::{ComponentHandle, ModelRc, VecModel};
use tokio::sync::mpsc;

use self::center::{Center, Entry};
use crate::bars::{Opened, opened};
use crate::panel;
use crate::pictures::Pictures;
use deskmat_core::clock::Moment;

/// The list scrolls when it would be higher.
const PANEL_MAX_HEIGHT: u32 = 640;
/// How often the popups' time is counted down.
pub const TICK: Duration = Duration::from_millis(100);

pub struct Notifications {
    pub popups: NotificationPopups,
    pub panel: NotificationPanel,
    popups_surface: Surface,
    panel_surface: Surface,
    center: RefCell<Center>,
    config: RefCell<NotificationConfig>,
    replies: mpsc::UnboundedSender<NotificationReply>,
    pictures: Rc<Pictures>,
    count: Cell<usize>,
}

impl Notifications {
    pub fn new(
        windows: &Windows,
        config: &NotificationConfig,
        replies: mpsc::UnboundedSender<NotificationReply>,
        pictures: Rc<Pictures>,
    ) -> Result<Self> {
        let spec = panel::corner("deskmat-notifications", config.width);
        let panel_spec = panel::spec("deskmat-notification-panel", config.width);
        let (popups, popups_surface) = windows.create(spec, NotificationPopups::new)?;
        let (panel, panel_surface) = windows.create(panel_spec, NotificationPanel::new)?;
        Ok(Self {
            popups,
            panel,
            popups_surface,
            panel_surface,
            center: RefCell::default(),
            config: RefCell::new(config.clone()),
            replies,
            pictures,
            count: Cell::default(),
        })
    }

    pub fn configure(&self, config: &NotificationConfig, bar: BarPosition) {
        self.config.replace(config.clone());
        let popups = match config.position {
            NotificationPosition::TopLeft => Anchor::TOP | Anchor::LEFT,
            NotificationPosition::TopRight => Anchor::TOP | Anchor::RIGHT,
            NotificationPosition::BottomLeft => Anchor::BOTTOM | Anchor::LEFT,
            NotificationPosition::BottomRight => Anchor::BOTTOM | Anchor::RIGHT,
        };
        for (surface, anchor) in [
            (&self.popups_surface, popups),
            (&self.panel_surface, panel::anchor(bar)),
        ] {
            surface.update(|spec| {
                spec.size.0 = config.width;
                spec.anchor = anchor;
            });
        }
    }

    /// Fit the surfaces to what they show.
    pub fn fit(&self) {
        let fit = |surface: &Surface, height: f32, most: u32| {
            surface.update(|spec| spec.size.1 = (height.ceil() as u32).clamp(1, most));
        };
        fit(
            &self.popups_surface,
            self.popups.get_content_height(),
            u32::MAX,
        );
        fit(
            &self.panel_surface,
            self.panel.get_content_height(),
            PANEL_MAX_HEIGHT,
        );
    }

    pub fn count(&self) -> usize {
        self.count.get()
    }

    /// Whether a popup is waiting for its time to run out.
    pub fn is_counting(&self) -> bool {
        self.center.borrow().is_counting()
    }

    pub fn is_open(&self) -> bool {
        self.panel_surface.is_shown()
    }

    pub fn opened(&self) -> Opened {
        opened(&self.panel_surface)
    }

    pub fn open(&self, output: Option<&str>) -> Result<()> {
        self.panel_surface
            .update(|spec| spec.output = output.map(String::from));
        // The list shows them all; the popups would only cover it.
        self.change(|center| {
            let shown: Vec<u32> = center.popups().map(|entry| entry.notification.id).collect();
            for id in shown {
                center.put_away(id);
            }
        })?;
        self.panel.show()?;
        self.panel.invoke_take_focus();
        Ok(())
    }

    pub fn close(&self) -> Result<()> {
        self.panel.hide()?;
        Ok(())
    }

    pub fn receive(&self, notification: Notification) -> Result<()> {
        let config = self.config.borrow().clone();
        self.change(|center| center.receive(notification, Moment::now().time(), &config))
    }

    pub fn withdraw(&self, id: u32) -> Result<()> {
        self.change(|center| center.withdraw(id))
    }

    pub fn dismiss(&self, id: i32) -> Result<()> {
        self.change(|center| center.dismiss(id as u32))
    }

    pub fn dismiss_all(&self) -> Result<()> {
        self.change(Center::dismiss_all)
    }

    pub fn invoke(&self, id: i32, key: &str) -> Result<()> {
        self.change(|center| {
            center.invoke(id as u32, key);
        })
    }

    /// A press on the notification itself: what it is about, or else "read".
    pub fn press(&self, id: i32) -> Result<()> {
        self.change(|center| {
            if !center.invoke(id as u32, DEFAULT_ACTION) {
                center.put_away(id as u32);
            }
        })
    }

    /// Count the popups' time down, but not while the user reads one.
    pub fn tick(&self) -> Result<()> {
        if self.popups.get_has_hover() {
            return Ok(());
        }
        if self.center.borrow_mut().pass(TICK) {
            self.change(|_| {})?;
        }
        Ok(())
    }

    /// Change the notifications, then show the result and tell the applications.
    fn change(&self, change: impl FnOnce(&mut Center)) -> Result<()> {
        let mut center = self.center.borrow_mut();
        change(&mut center);
        for reply in center.take_replies() {
            // Without the service there is nobody to tell.
            let _ = self.replies.send(reply);
        }
        self.count.set(center.len());

        let mut popups: Vec<_> = center.popups().map(|entry| self.item(entry)).collect();
        // The newest is always the one next to the edge.
        if matches!(
            self.config.borrow().position,
            NotificationPosition::BottomLeft | NotificationPosition::BottomRight
        ) {
            popups.reverse();
        }
        let all: Vec<_> = center.all().map(|entry| self.item(entry)).collect();
        drop(center);

        let any = !popups.is_empty();
        self.popups.set_items(ModelRc::new(VecModel::from(popups)));
        self.panel.set_items(ModelRc::new(VecModel::from(all)));
        self.fit();
        if any && !self.is_open() {
            self.popups.show()?;
        } else {
            self.popups.hide()?;
        }
        Ok(())
    }

    fn item(&self, entry: &Entry) -> NotificationItem {
        let notification = &entry.notification;
        let picture = notification
            .image
            .as_ref()
            .and_then(|image| self.pictures.picture(image));
        let actions: Vec<_> = notification
            .actions
            .iter()
            // That one is the press on the notification itself.
            .filter(|action| action.key != DEFAULT_ACTION)
            .map(|action| NotificationActionItem {
                key: action.key.as_str().into(),
                label: action.label.as_str().into(),
            })
            .collect();
        NotificationItem {
            id: notification.id as i32,
            app_name: notification.app_name.as_str().into(),
            time: entry.time.as_str().into(),
            summary: notification.summary.as_str().into(),
            body: notification.body.as_str().into(),
            has_picture: picture.is_some(),
            picture: picture.unwrap_or_default(),
            is_critical: notification.urgency == Urgency::Critical,
            actions: ModelRc::new(VecModel::from(actions)),
        }
    }
}
