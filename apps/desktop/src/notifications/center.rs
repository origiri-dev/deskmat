//! Which notifications there are, and which of them show as popups.

use std::time::Duration;

use deskmat_core::config::NotificationConfig;
use deskmat_core::models::{CloseReason, Notification, NotificationReply, Timeout, Urgency};

/// More than this many are not kept.
const KEPT: usize = 50;

#[derive(Debug)]
pub struct Entry {
    pub notification: Notification,
    /// When it came, as shown.
    pub time: String,
    popup: Option<Popup>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Popup {
    /// `None` stays until the user closes it.
    remaining: Option<Duration>,
}

/// The notifications the user has not dealt with, oldest first. What their
/// applications have to be told is collected in `replies`.
#[derive(Debug, Default)]
pub struct Center {
    entries: Vec<Entry>,
    replies: Vec<NotificationReply>,
}

impl Center {
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Newest first.
    pub fn all(&self) -> impl Iterator<Item = &Entry> {
        self.entries.iter().rev()
    }

    /// Those that show as popups, newest first.
    pub fn popups(&self) -> impl Iterator<Item = &Entry> {
        self.all().filter(|entry| entry.popup.is_some())
    }

    /// Whether a popup is waiting for its time to run out.
    pub fn is_counting(&self) -> bool {
        self.popups()
            .any(|entry| entry.popup.is_some_and(|popup| popup.remaining.is_some()))
    }

    pub fn take_replies(&mut self) -> Vec<NotificationReply> {
        std::mem::take(&mut self.replies)
    }

    /// Take a new notification, or a new version of one that is there.
    pub fn receive(
        &mut self,
        notification: Notification,
        time: String,
        config: &NotificationConfig,
    ) {
        let remaining = match (notification.urgency, notification.timeout) {
            (Urgency::Critical, _) | (_, Timeout::Never) => None,
            (_, Timeout::After(time)) => Some(time),
            (_, Timeout::Default) => Some(Duration::from_secs(config.default_timeout_secs.into())),
        };
        self.entries
            .retain(|entry| entry.notification.id != notification.id);
        self.entries.push(Entry {
            notification,
            time,
            popup: Some(Popup { remaining }),
        });

        while self.popups().count() > config.max_visible.max(1) {
            // The oldest makes room, but one that is critical last.
            let oldest = |critical: bool| {
                self.entries.iter().position(|entry| {
                    entry.popup.is_some()
                        && (entry.notification.urgency == Urgency::Critical) == critical
                })
            };
            let Some(index) = oldest(false).or_else(|| oldest(true)) else {
                break;
            };
            self.end_popup(index);
        }
        while self.entries.len() > KEPT {
            self.close(0, CloseReason::Expired);
        }
    }

    /// Let `elapsed` pass for the popups. Whether any of them ended.
    pub fn pass(&mut self, elapsed: Duration) -> bool {
        let mut ended = false;
        for index in (0..self.entries.len()).rev() {
            let Some(remaining) = self.entries[index]
                .popup
                .as_mut()
                .and_then(|popup| popup.remaining.as_mut())
            else {
                continue;
            };
            *remaining = remaining.saturating_sub(elapsed);
            if remaining.is_zero() {
                self.end_popup(index);
                ended = true;
            }
        }
        ended
    }

    /// The user read the popup: it leaves the screen but stays in the list.
    pub fn put_away(&mut self, id: u32) {
        if let Some(index) = self.index(id) {
            self.end_popup(index);
        }
    }

    /// The user is done with it.
    pub fn dismiss(&mut self, id: u32) {
        if let Some(index) = self.index(id) {
            self.close(index, CloseReason::Dismissed);
        }
    }

    pub fn dismiss_all(&mut self) {
        while !self.entries.is_empty() {
            self.close(0, CloseReason::Dismissed);
        }
    }

    /// Its application took it back.
    pub fn withdraw(&mut self, id: u32) {
        if let Some(index) = self.index(id) {
            self.close(index, CloseReason::Withdrawn);
        }
    }

    /// The user chose the action `key`. Whether the notification offers it.
    pub fn invoke(&mut self, id: u32, key: &str) -> bool {
        let Some(index) = self.index(id) else {
            return false;
        };
        let notification = &self.entries[index].notification;
        if !notification.actions.iter().any(|action| action.key == key) {
            return false;
        }
        let resident = notification.resident;
        self.replies.push(NotificationReply::ActionInvoked {
            id,
            key: key.to_string(),
        });
        if resident {
            self.end_popup(index);
        } else {
            self.close(index, CloseReason::Dismissed);
        }
        true
    }

    fn index(&self, id: u32) -> Option<usize> {
        self.entries
            .iter()
            .position(|entry| entry.notification.id == id)
    }

    fn end_popup(&mut self, index: usize) {
        if self.entries[index].notification.transient {
            self.close(index, CloseReason::Expired);
        } else {
            self.entries[index].popup = None;
        }
    }

    fn close(&mut self, index: usize, reason: CloseReason) {
        let id = self.entries.remove(index).notification.id;
        self.replies.push(NotificationReply::Closed { id, reason });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use deskmat_core::models::NotificationAction;

    fn notification(id: u32) -> Notification {
        Notification {
            id,
            app_name: String::new(),
            image: None,
            summary: String::new(),
            body: String::new(),
            urgency: Urgency::Normal,
            actions: vec![NotificationAction {
                key: "open".into(),
                label: "Open".into(),
            }],
            timeout: Timeout::Default,
            transient: false,
            resident: false,
        }
    }

    fn center(notifications: impl IntoIterator<Item = Notification>) -> Center {
        let config = NotificationConfig {
            max_visible: 2,
            default_timeout_secs: 5,
            ..NotificationConfig::default()
        };
        let mut center = Center::default();
        for notification in notifications {
            center.receive(notification, String::new(), &config);
        }
        center
    }

    fn ids<'a>(entries: impl Iterator<Item = &'a Entry>) -> Vec<u32> {
        entries.map(|entry| entry.notification.id).collect()
    }

    fn closed(id: u32, reason: CloseReason) -> NotificationReply {
        NotificationReply::Closed { id, reason }
    }

    #[test]
    fn a_popup_that_runs_out_stays_in_the_list() {
        let mut center = center([notification(1)]);
        assert!(!center.pass(Duration::from_secs(4)));
        assert_eq!(ids(center.popups()), [1]);
        assert!(center.pass(Duration::from_secs(1)));
        assert!(ids(center.popups()).is_empty());
        assert_eq!(ids(center.all()), [1]);
        assert!(center.take_replies().is_empty());
        assert!(!center.is_counting());
    }

    #[test]
    fn a_transient_one_is_gone_with_its_popup() {
        let mut center = center([Notification {
            transient: true,
            timeout: Timeout::After(Duration::from_secs(1)),
            ..notification(1)
        }]);
        center.pass(Duration::from_secs(1));
        assert_eq!(center.len(), 0);
        assert_eq!(center.take_replies(), [closed(1, CloseReason::Expired)]);
    }

    #[test]
    fn a_critical_one_stays_until_closed_and_makes_room_last() {
        let critical = Notification {
            urgency: Urgency::Critical,
            timeout: Timeout::After(Duration::from_secs(1)),
            ..notification(1)
        };
        let mut center = center([critical, notification(2), notification(3)]);
        assert_eq!(ids(center.popups()), [3, 1]);
        center.pass(Duration::from_secs(60));
        assert_eq!(ids(center.popups()), [1]);
        center.dismiss(1);
        assert_eq!(center.take_replies(), [closed(1, CloseReason::Dismissed)]);
    }

    #[test]
    fn a_new_version_takes_the_place_of_the_old() {
        let mut center = center([notification(1), notification(2), notification(1)]);
        assert_eq!(ids(center.all()), [1, 2]);
        assert!(center.take_replies().is_empty());
        center.withdraw(2);
        assert_eq!(center.take_replies(), [closed(2, CloseReason::Withdrawn)]);
    }

    #[test]
    fn an_action_reaches_the_application() {
        let resident = Notification {
            resident: true,
            ..notification(2)
        };
        let mut center = center([notification(1), resident]);
        assert!(!center.invoke(1, "default"));
        assert!(center.invoke(1, "open"));
        assert!(center.invoke(2, "open"));
        let invoked = |id| NotificationReply::ActionInvoked {
            id,
            key: "open".into(),
        };
        assert_eq!(
            center.take_replies(),
            [invoked(1), closed(1, CloseReason::Dismissed), invoked(2)]
        );
        assert_eq!(ids(center.all()), [2]);
    }

    #[test]
    fn the_list_does_not_grow_without_end() {
        let mut center = center((1..=KEPT as u32 + 1).map(notification));
        assert_eq!(center.len(), KEPT);
        assert_eq!(center.take_replies(), [closed(1, CloseReason::Expired)]);
    }
}
