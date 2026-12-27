//! Media on screen: what the bar says about it, and the panel to control it.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use anyhow::Result;
use deskmat_core::config::BarPosition;
use deskmat_core::models::{NotificationImage, Playback, Player, PlayerAction, PlayerCommand};
use deskmat_platform::{Surface, Windows};
use deskmat_ui::{MediaPanel, PlayerItem};
use slint::{ComponentHandle, Model, ModelRc, Timer, TimerMode, VecModel};
use tokio::sync::mpsc;

use crate::bars::{Opened, opened};
use crate::panel;
use crate::pictures::Pictures;

const WIDTH: u32 = 360;
const MAX_HEIGHT: u32 = 640;
/// Dragging the slider moves it many times; the player is told when it rests.
const REST: Duration = Duration::from_millis(150);

/// What the bar shows of the player in use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NowPlaying {
    pub title: String,
    pub is_playing: bool,
}

pub struct Media {
    pub panel: MediaPanel,
    surface: Surface,
    players: RefCell<Vec<Player>>,
    commands: mpsc::UnboundedSender<PlayerCommand>,
    pictures: Rc<Pictures>,
    /// Runs while the user drags the slider.
    dragging: Timer,
}

impl Media {
    pub fn new(
        windows: &Windows,
        commands: mpsc::UnboundedSender<PlayerCommand>,
        pictures: Rc<Pictures>,
    ) -> Result<Self> {
        let (panel, surface) =
            windows.create(panel::spec("deskmat-media-panel", WIDTH), MediaPanel::new)?;
        Ok(Self {
            panel,
            surface,
            players: RefCell::default(),
            commands,
            pictures,
            dragging: Timer::default(),
        })
    }

    pub fn configure(&self, bar: BarPosition) {
        self.surface.update(|spec| spec.anchor = panel::anchor(bar));
    }

    /// Fit the panel to what it shows.
    pub fn fit(&self) {
        let height = self.panel.get_content_height().ceil() as u32;
        self.surface
            .update(|spec| spec.size.1 = height.clamp(1, MAX_HEIGHT));
    }

    pub fn opened(&self) -> Opened {
        opened(&self.surface)
    }

    pub fn is_open(&self) -> bool {
        self.surface.is_shown()
    }

    /// Open the panel, if there is anything to control.
    pub fn open(&self, output: Option<&str>) -> Result<()> {
        if self.players.borrow().is_empty() {
            return Ok(());
        }
        self.surface
            .update(|spec| spec.output = output.map(String::from));
        self.show();
        self.fit();
        self.panel.show()?;
        self.panel.invoke_take_focus();
        Ok(())
    }

    pub fn close(&self) -> Result<()> {
        self.panel.hide()?;
        Ok(())
    }

    pub fn now_playing(&self) -> Option<NowPlaying> {
        self.players.borrow().first().map(|player| NowPlaying {
            title: player.title.clone(),
            is_playing: player.playback == Playback::Playing,
        })
    }

    pub fn change(&self, players: Vec<Player>) -> Result<()> {
        let none = players.is_empty();
        self.players.replace(players);
        if none {
            return self.close();
        }
        if self.is_open() {
            self.show();
        }
        Ok(())
    }

    /// Show how far the players are by now.
    pub fn tick(&self) {
        if self.is_open() {
            self.show();
        }
    }

    /// Have the player at `index` do something; the first is the one in use.
    /// Whether there is such a player.
    pub fn command(&self, index: usize, action: PlayerAction) -> bool {
        let players = self.players.borrow();
        let Some(player) = players.get(index) else {
            return false;
        };
        // Without the service there are no players either.
        let _ = self.commands.send(PlayerCommand {
            bus_name: player.bus_name.clone(),
            action,
        });
        true
    }

    /// The user moved the slider of the player at `index`.
    pub fn seek(&self, index: usize, seconds: f32) {
        let Some(command) = self
            .players
            .borrow()
            .get(index)
            .map(|player| PlayerCommand {
                bus_name: player.bus_name.clone(),
                action: PlayerAction::Seek {
                    track: player.track.clone(),
                    from: player.position_at(Instant::now()),
                    to: Duration::from_secs_f32(seconds.max(0.0)),
                },
            })
        else {
            return;
        };
        let commands = self.commands.clone();
        self.dragging.start(TimerMode::SingleShot, REST, move || {
            let _ = commands.send(command.clone());
        });
    }

    fn show(&self) {
        // The slider belongs to the user while they drag it.
        if self.dragging.running() {
            return;
        }
        let now = Instant::now();
        let items: Vec<PlayerItem> = self
            .players
            .borrow()
            .iter()
            .map(|player| self.item(player, now))
            .collect();
        // Rows stay when only what they show changes: a press on one goes on.
        let model = self.panel.get_players();
        if model.row_count() == items.len() {
            for (row, item) in items.into_iter().enumerate() {
                if model.row_data(row).as_ref() != Some(&item) {
                    model.set_row_data(row, item);
                }
            }
        } else {
            self.panel.set_players(ModelRc::new(VecModel::from(items)));
        }
    }

    fn item(&self, player: &Player, now: Instant) -> PlayerItem {
        let picture = player
            .art
            .as_ref()
            .and_then(|path| self.pictures.cover(path))
            .or_else(|| {
                let icon = NotificationImage::Icon(player.icon.clone()?);
                self.pictures.notification(&icon)
            });
        let position = player.position_at(now);
        PlayerItem {
            name: player.name.as_str().into(),
            title: player.title.as_str().into(),
            artist: player.artist.as_str().into(),
            has_picture: picture.is_some(),
            picture: picture.unwrap_or_default(),
            is_playing: player.playback == Playback::Playing,
            can_toggle: player.can_toggle,
            can_go_next: player.can_go_next,
            can_go_previous: player.can_go_previous,
            can_seek: player.can_seek,
            length: player.length.unwrap_or_default().as_secs() as f32,
            position: position.as_secs() as f32,
            length_text: clock(player.length.unwrap_or_default()).into(),
            position_text: clock(position).into(),
        }
    }
}

/// A length of time as `3:05` or `1:03:05`.
fn clock(time: Duration) -> String {
    let seconds = time.as_secs();
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_show_hours_only_when_there_are_any() {
        assert_eq!(clock(Duration::from_secs(5)), "0:05");
        assert_eq!(clock(Duration::from_secs(605)), "10:05");
        assert_eq!(clock(Duration::from_secs(3785)), "1:03:05");
    }
}
