//! Media players on the bus (MPRIS2): what they play, and controlling them.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use anyhow::Result;
use deskmat_core::events::ShellEvent;
use deskmat_core::models::{Playback, Player, PlayerAction, PlayerCommand};
use futures_util::{StreamExt, future, stream};
use tokio::sync::mpsc;
use tokio::time::{Instant as Deadline, timeout, timeout_at};
use tracing::warn;
use zbus::message::Type;
use zbus::names::InterfaceName;
use zbus::zvariant::{ObjectPath, OwnedValue, Value};
use zbus::{Connection, MatchRule, MessageStream, fdo};

use crate::uri;

const NAMES: &str = "org.mpris.MediaPlayer2";
const PATH: &str = "/org/mpris/MediaPlayer2";
const ROOT: InterfaceName<'static> = InterfaceName::from_static_str_unchecked(NAMES);
const PLAYER: InterfaceName<'static> =
    InterfaceName::from_static_str_unchecked("org.mpris.MediaPlayer2.Player");
/// What a player without a current track calls it.
const NO_TRACK: &str = "/org/mpris/MediaPlayer2/TrackList/NoTrack";

/// Changes come in bursts; this long after the first, the players are asked once.
const BURST: Duration = Duration::from_millis(50);
/// A player that takes longer is left out.
const PATIENCE: Duration = Duration::from_millis(500);

type Properties = HashMap<String, OwnedValue>;

/// Report the players now and after every change, and carry out `commands`,
/// until the bus or the shell goes.
pub async fn run(
    events: mpsc::Sender<ShellEvent>,
    mut commands: mpsc::UnboundedReceiver<PlayerCommand>,
) -> Result<()> {
    let connection = Connection::session().await?;
    let signals = || MatchRule::builder().msg_type(Type::Signal);
    let come_and_go = signals()
        .sender("org.freedesktop.DBus")?
        .member("NameOwnerChanged")?
        .arg0ns(NAMES)?
        .build();
    let changes = signals().path(PATH)?.build();
    let mut signals = stream::select(
        MessageStream::for_match_rule(come_and_go, &connection, None).await?,
        MessageStream::for_match_rule(changes, &connection, None).await?,
    );

    let mut recent = Recent::default();
    loop {
        let players = recent.sort(players(&connection).await?);
        events.send(ShellEvent::PlayersChanged(players)).await?;

        tokio::select! {
            signal = signals.next() => {
                if signal.is_none() {
                    return Ok(());
                }
            }
            command = commands.recv() => {
                let Some(command) = command else {
                    return Ok(());
                };
                if let Err(error) = perform(&connection, &command).await {
                    warn!("{} did not take a command: {error}", command.bus_name);
                }
            }
        }
        let end = Deadline::now() + BURST;
        while let Ok(signal) = timeout_at(end, signals.next()).await {
            if signal.is_none() {
                return Ok(());
            }
        }
    }
}

/// Puts the player the user most likely means first.
#[derive(Debug, Default)]
struct Recent {
    /// Bus names, the one that started playing last first.
    started: Vec<String>,
    playing: Vec<String>,
}

impl Recent {
    /// Those that play, then those that played last.
    fn sort(&mut self, mut players: Vec<Player>) -> Vec<Player> {
        let playing: Vec<String> = players
            .iter()
            .filter(|player| player.playback == Playback::Playing)
            .map(|player| player.bus_name.clone())
            .collect();
        for name in playing.iter().filter(|name| !self.playing.contains(name)) {
            self.started.retain(|started| started != name);
            self.started.insert(0, name.clone());
        }
        self.playing = playing;
        self.started
            .retain(|name| players.iter().any(|player| player.bus_name == *name));

        players.sort_by_key(|player| {
            let started = self
                .started
                .iter()
                .position(|name| *name == player.bus_name)
                .unwrap_or(usize::MAX);
            (player.playback != Playback::Playing, started)
        });
        players
    }
}

async fn players(connection: &Connection) -> Result<Vec<Player>> {
    let names = fdo::DBusProxy::new(connection).await?.list_names().await?;
    let names = names
        .iter()
        .map(|name| name.as_str())
        .filter(|name| name.starts_with("org.mpris.MediaPlayer2."))
        // It repeats the other players.
        .filter(|name| *name != "org.mpris.MediaPlayer2.playerctld");
    let players = future::join_all(names.map(|name| async move {
        match timeout(PATIENCE, ask(connection, name)).await {
            Ok(Ok(player)) => player,
            // It may have gone in the meantime.
            Ok(Err(error)) => {
                tracing::debug!("{name} does not tell what it plays: {error}");
                None
            }
            Err(_) => {
                warn!("{name} does not answer");
                None
            }
        }
    }))
    .await;
    Ok(players.into_iter().flatten().collect())
}

async fn ask(connection: &Connection, name: &str) -> zbus::Result<Option<Player>> {
    let proxy = fdo::PropertiesProxy::builder(connection)
        .destination(name)?
        .path(PATH)?
        .build()
        .await?;
    let (root, player) = future::try_join(proxy.get_all(ROOT), proxy.get_all(PLAYER)).await?;
    Ok(read(name, &root, &player, Instant::now()))
}

/// `None` for a player that has nothing to play.
fn read(
    bus_name: &str,
    root: &Properties,
    player: &Properties,
    read_at: Instant,
) -> Option<Player> {
    let metadata: Properties = player
        .get("Metadata")
        .and_then(|value| value.try_clone().ok()?.try_into().ok())
        .unwrap_or_default();
    let playback = match text(player, "PlaybackStatus").as_deref() {
        Some("Playing") => Playback::Playing,
        Some("Paused") => Playback::Paused,
        _ => Playback::Stopped,
    };
    let title = text(&metadata, "xesam:title").unwrap_or_default();
    if title.is_empty() && playback != Playback::Playing {
        return None;
    }
    let can = |name| {
        matches!(
            player.get(name).map(|value| &**value),
            Some(Value::Bool(true))
        )
    };
    let name = text(root, "Identity").unwrap_or_else(|| {
        bus_name
            .trim_start_matches("org.mpris.MediaPlayer2.")
            .to_string()
    });
    Some(Player {
        bus_name: bus_name.to_string(),
        title: if title.is_empty() {
            name.clone()
        } else {
            title
        },
        name,
        icon: text(root, "DesktopEntry"),
        playback,
        track: text(&metadata, "mpris:trackid").filter(|track| track != NO_TRACK),
        artist: texts(&metadata, "xesam:artist").join(", "),
        art: text(&metadata, "mpris:artUrl").and_then(|address| uri::file(&address)),
        can_toggle: can("CanPause") || can("CanPlay"),
        can_go_next: can("CanGoNext"),
        can_go_previous: can("CanGoPrevious"),
        can_seek: can("CanSeek"),
        length: micros(&metadata, "mpris:length").filter(|length| !length.is_zero()),
        position: micros(player, "Position").unwrap_or_default(),
        rate: match player.get("Rate").map(|value| &**value) {
            Some(Value::F64(rate)) => *rate,
            _ => 1.0,
        },
        read_at,
    })
}

fn text(properties: &Properties, name: &str) -> Option<String> {
    match &**properties.get(name)? {
        Value::Str(text) => Some(text.to_string()),
        Value::ObjectPath(path) => Some(path.to_string()),
        _ => None,
    }
    .filter(|text| !text.is_empty())
}

fn texts(properties: &Properties, name: &str) -> Vec<String> {
    match properties.get(name).map(|value| &**value) {
        Some(Value::Array(list)) => list
            .iter()
            .filter_map(|item| match item {
                Value::Str(text) if !text.is_empty() => Some(text.to_string()),
                _ => None,
            })
            .collect(),
        // Some players send one instead of a list.
        Some(Value::Str(text)) if !text.is_empty() => vec![text.to_string()],
        _ => Vec::new(),
    }
}

/// A time in microseconds, in whichever number type the player uses.
fn micros(properties: &Properties, name: &str) -> Option<Duration> {
    let micros = match &**properties.get(name)? {
        Value::I64(number) => u64::try_from(*number).ok()?,
        Value::U64(number) => *number,
        Value::I32(number) => u64::try_from(*number).ok()?,
        Value::U32(number) => u64::from(*number),
        Value::F64(number) if *number >= 0.0 => *number as u64,
        _ => return None,
    };
    // Streams without an end say so with the largest number.
    (micros < i64::MAX as u64).then(|| Duration::from_micros(micros))
}

async fn perform(connection: &Connection, command: &PlayerCommand) -> zbus::Result<()> {
    let name = command.bus_name.as_str();
    let to = Some(name);
    let on = Some(PLAYER);
    let done = async {
        match &command.action {
            PlayerAction::Toggle => connection.call_method(to, PATH, on, "PlayPause", &()).await,
            PlayerAction::Next => connection.call_method(to, PATH, on, "Next", &()).await,
            PlayerAction::Previous => connection.call_method(to, PATH, on, "Previous", &()).await,
            PlayerAction::Seek {
                track,
                from,
                to: target,
            } => {
                let track = track.as_deref().map(ObjectPath::try_from);
                if let Some(Ok(track)) = track {
                    let target = target.as_micros() as i64;
                    connection
                        .call_method(to, PATH, on, "SetPosition", &(track, target))
                        .await
                } else {
                    let by = target.as_micros() as i64 - from.as_micros() as i64;
                    connection.call_method(to, PATH, on, "Seek", &by).await
                }
            }
        }
    };
    match timeout(PATIENCE, done).await {
        Ok(answer) => answer.map(|_| ()),
        Err(_) => Err(zbus::Error::Failure("no answer".into())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn properties(entries: Vec<(&str, Value<'_>)>) -> Properties {
        entries
            .into_iter()
            .map(|(name, value)| (name.to_string(), value.try_into().unwrap()))
            .collect()
    }

    fn player(name: &str, playback: &str) -> Player {
        let metadata = HashMap::from([
            ("xesam:title", Value::from("曲")),
            ("xesam:artist", Value::from(vec!["A", "B"])),
            ("mpris:length", Value::from(5_000_000u64)),
            ("mpris:artUrl", Value::from("file:///a%20b.png")),
            ("mpris:trackid", Value::from(NO_TRACK)),
        ]);
        let player = properties(vec![
            ("PlaybackStatus", playback.into()),
            ("Metadata", metadata.into()),
            ("CanPause", true.into()),
            ("Position", 1_000_000i64.into()),
        ]);
        let root = properties(vec![("Identity", "Player".into())]);
        read(name, &root, &player, Instant::now()).unwrap()
    }

    #[test]
    fn a_player_reads_whatever_types_it_uses() {
        let player = player("org.mpris.MediaPlayer2.x", "Paused");
        assert_eq!(player.title, "曲");
        assert_eq!(player.artist, "A, B");
        assert_eq!(player.length, Some(Duration::from_secs(5)));
        assert_eq!(player.position, Duration::from_secs(1));
        assert_eq!(player.art, Some("/a b.png".into()));
        assert_eq!(player.track, None);
        assert!(player.can_toggle && !player.can_seek);
    }

    #[test]
    fn a_player_with_nothing_to_play_is_left_out() {
        let nothing = properties(vec![("PlaybackStatus", "Stopped".into())]);
        assert!(read("x", &nothing, &nothing, Instant::now()).is_none());
    }

    #[test]
    fn the_player_in_use_comes_first_and_stays_when_paused() {
        let mut recent = Recent::default();
        let mut order = |a, b| {
            recent
                .sort(vec![player("a", a), player("b", b)])
                .into_iter()
                .map(|player| player.bus_name)
                .collect::<Vec<_>>()
        };
        assert_eq!(order("Paused", "Playing"), ["b", "a"]);
        assert_eq!(order("Paused", "Paused"), ["b", "a"]);
        assert_eq!(order("Playing", "Paused"), ["a", "b"]);
        assert_eq!(order("Playing", "Playing"), ["b", "a"]);
        assert_eq!(order("Playing", "Paused"), ["a", "b"]);
    }
}
