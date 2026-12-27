//! Media players.

use std::path::PathBuf;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Playback {
    Playing,
    Paused,
    #[default]
    Stopped,
}

/// A media player and what it plays.
#[derive(Debug, Clone, PartialEq)]
pub struct Player {
    /// Its name on the bus, which commands go to.
    pub bus_name: String,
    /// The name the user knows it by.
    pub name: String,
    pub icon: Option<String>,
    pub playback: Playback,
    /// Tells the tracks apart, where the player does.
    pub track: Option<String>,
    pub title: String,
    pub artist: String,
    pub art: Option<PathBuf>,
    pub can_toggle: bool,
    pub can_go_next: bool,
    pub can_go_previous: bool,
    pub can_seek: bool,
    pub length: Option<Duration>,
    /// Where it was at `read_at`.
    pub position: Duration,
    pub rate: f64,
    pub read_at: Instant,
}

impl Player {
    /// Where it is at `now`: players do not report that they go on playing.
    pub fn position_at(&self, now: Instant) -> Duration {
        let mut position = self.position;
        if self.playback == Playback::Playing {
            position += now
                .saturating_duration_since(self.read_at)
                .mul_f64(self.rate.clamp(0.0, 16.0));
        }
        self.length.map_or(position, |length| position.min(length))
    }
}

/// What the user wants of the player `bus_name`.
#[derive(Debug, Clone, PartialEq)]
pub struct PlayerCommand {
    pub bus_name: String,
    pub action: PlayerAction,
}

#[derive(Debug, Clone, PartialEq)]
pub enum PlayerAction {
    Toggle,
    Next,
    Previous,
    /// Go to `to` in the track the player was at `from` of.
    Seek {
        track: Option<String>,
        from: Duration,
        to: Duration,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_playing_track_goes_on_until_its_end() {
        let read_at = Instant::now();
        let mut player = Player {
            bus_name: String::new(),
            name: String::new(),
            icon: None,
            playback: Playback::Playing,
            track: None,
            title: String::new(),
            artist: String::new(),
            art: None,
            can_toggle: true,
            can_go_next: false,
            can_go_previous: false,
            can_seek: true,
            length: Some(Duration::from_secs(100)),
            position: Duration::from_secs(10),
            rate: 2.0,
            read_at,
        };
        let at = |player: &Player, after| player.position_at(read_at + Duration::from_secs(after));
        assert_eq!(at(&player, 5), Duration::from_secs(20));
        assert_eq!(at(&player, 500), Duration::from_secs(100));
        player.playback = Playback::Paused;
        assert_eq!(at(&player, 5), Duration::from_secs(10));
    }
}
