//! Volumes and sound devices, over the PulseAudio protocol, which PipeWire
//! speaks too.

use std::collections::HashMap;
use std::ffi::{CStr, CString};
use std::io::Cursor;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use deskmat_core::events::ShellEvent;
use deskmat_core::models::{Audio, AudioChange, AudioCommand, AudioItem, AudioTarget};
use pulseaudio::protocol::{
    self, AuthParams, AuthReply, ChannelVolume, Command, CommandReply, CommandTag, DESCRIPTOR_SIZE,
    MAX_MEMBLOCKQ_LENGTH, MAX_VERSION, Prop, Props, ServerInfo, SetClientNameReply,
    SetDeviceMuteParams, SetDeviceVolumeParams, SetStreamMuteParams, SetStreamVolumeParams,
    SinkInfo, SinkInputInfo, SourceInfo, SubscriptionMask, TagStructReader, Volume,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::UnixStream;
use tokio::net::unix::{OwnedReadHalf, OwnedWriteHalf};
use tokio::sync::mpsc;
use tokio::time::{Instant, sleep, timeout, timeout_at};
use tracing::{debug, warn};

/// Changes come in bursts; this long after the first, the state is asked for once.
const BURST: Duration = Duration::from_millis(10);
const PATIENCE: Duration = Duration::from_secs(2);
/// Between attempts to reach a sound server that is gone.
const RETRY: Duration = Duration::from_secs(2);

/// Report the devices now and after every change, and carry out `commands`,
/// for as long as the shell listens.
pub async fn run(
    events: mpsc::Sender<ShellEvent>,
    mut commands: mpsc::UnboundedReceiver<AudioCommand>,
) {
    loop {
        if let Err(error) = follow(&events, &mut commands).await {
            debug!("The sound server is not there: {error:#}");
        }
        // Without a server there are no devices.
        if events
            .send(ShellEvent::AudioChanged(Audio::default()))
            .await
            .is_err()
        {
            return;
        }
        sleep(RETRY).await;
    }
}

async fn follow(
    events: &mpsc::Sender<ShellEvent>,
    commands: &mut mpsc::UnboundedReceiver<AudioCommand>,
) -> Result<()> {
    let mut server = Server::connect().await?;
    server
        .tell(Command::Subscribe(
            SubscriptionMask::SINK
                | SubscriptionMask::SOURCE
                | SubscriptionMask::SINK_INPUT
                | SubscriptionMask::SERVER,
        ))
        .await?;
    loop {
        server.has_changed = false;
        let state = State::read(&mut server).await?;
        events
            .send(ShellEvent::AudioChanged(state.audio.clone()))
            .await?;

        while !server.has_changed {
            tokio::select! {
                message = server.messages.recv() => {
                    server.note(&message.context("The sound server went away")?);
                    // The rest of the burst.
                    let end = Instant::now() + BURST;
                    while let Ok(message) = timeout_at(end, server.messages.recv()).await {
                        server.note(&message.context("The sound server went away")?);
                    }
                }
                command = commands.recv() => {
                    let command = command.context("The shell went away")?;
                    // While a slider is dragged, only where it got to counts.
                    let mut waiting = vec![command];
                    while let Ok(next) = commands.try_recv() {
                        waiting.retain(|earlier| !replaces(&next, earlier));
                        waiting.push(next);
                    }
                    for command in waiting {
                        let Some(request) = state.request(&command) else {
                            continue;
                        };
                        // What it is about may be gone by now.
                        if let Err(error) = server.tell(request).await {
                            warn!("The volume was not changed: {error:#}");
                        }
                    }
                }
            }
        }
    }
}

/// Whether `later` makes `earlier` pointless.
fn replaces(later: &AudioCommand, earlier: &AudioCommand) -> bool {
    later.target == earlier.target
        && matches!(
            (later.change, earlier.change),
            (AudioChange::Volume(_), AudioChange::Volume(_))
        )
}

/// A connection to the sound server.
struct Server {
    writer: OwnedWriteHalf,
    /// Whole messages, read by a task of their own so that waiting for one can
    /// be given up without losing half of it.
    messages: mpsc::Receiver<Vec<u8>>,
    version: u16,
    sequence: u32,
    has_changed: bool,
}

impl Server {
    async fn connect() -> Result<Self> {
        let path = pulseaudio::socket_path_from_env().context("There is no socket for it")?;
        let (reader, writer) = UnixStream::connect(&path)
            .await
            .with_context(|| format!("Failed to connect to {}", path.display()))?
            .into_split();
        let (sender, messages) = mpsc::channel(64);
        tokio::spawn(read_messages(reader, sender));
        let mut server = Self {
            writer,
            messages,
            version: MAX_VERSION,
            sequence: 0,
            has_changed: false,
        };

        let cookie = pulseaudio::cookie_path_from_env()
            .and_then(|path| std::fs::read(path).ok())
            .unwrap_or_default();
        let auth: AuthReply = server
            .ask(Command::Auth(AuthParams {
                version: MAX_VERSION,
                supports_shm: false,
                supports_memfd: false,
                cookie,
            }))
            .await?;
        server.version = auth.version.min(MAX_VERSION);
        let mut name = Props::new();
        name.set(Prop::ApplicationName, c"deskmat");
        let _: SetClientNameReply = server.ask(Command::SetClientName(name)).await?;
        Ok(server)
    }

    /// Send a command and wait for the answer to it.
    async fn send(&mut self, command: Command) -> Result<Vec<u8>> {
        self.sequence = self.sequence.wrapping_add(1);
        let mut message = Vec::new();
        protocol::write_command_message(&mut message, self.sequence, &command, self.version)?;
        self.writer.write_all(&message).await?;
        loop {
            let message = timeout(PATIENCE, self.messages.recv())
                .await
                .context("The sound server does not answer")?
                .context("The sound server went away")?;
            let mut cursor = Cursor::new(message.as_slice());
            let mut reader = TagStructReader::new(&mut cursor, self.version);
            let (tag, sequence): (CommandTag, u32) = (reader.read_enum()?, reader.read_u32()?);
            match tag {
                CommandTag::Reply if sequence == self.sequence => return Ok(message),
                CommandTag::Error if sequence == self.sequence => {
                    let error: protocol::PulseError = reader.read_enum()?;
                    bail!("The sound server refused: {error:?}");
                }
                _ => self.note(&message),
            }
        }
    }

    async fn tell(&mut self, command: Command) -> Result<()> {
        self.send(command).await.map(|_| ())
    }

    async fn ask<T: CommandReply>(&mut self, command: Command) -> Result<T> {
        let message = self.send(command).await?;
        let mut cursor = Cursor::new(message.as_slice());
        let mut reader = TagStructReader::new(&mut cursor, self.version);
        let _: (CommandTag, u32) = (reader.read_enum()?, reader.read_u32()?);
        Ok(reader.read()?)
    }

    /// Take a message nobody asked for.
    fn note(&mut self, message: &[u8]) {
        let mut cursor = Cursor::new(message);
        let tag = TagStructReader::new(&mut cursor, self.version).read_enum();
        if matches!(tag, Ok(CommandTag::SubscribeEvent)) {
            self.has_changed = true;
        }
    }
}

async fn read_messages(mut reader: OwnedReadHalf, messages: mpsc::Sender<Vec<u8>>) {
    let mut header = [0; DESCRIPTOR_SIZE];
    while reader.read_exact(&mut header).await.is_ok() {
        let Ok(descriptor) = protocol::read_descriptor(&mut header.as_slice()) else {
            return;
        };
        let length = descriptor.length as usize;
        if length > MAX_MEMBLOCKQ_LENGTH {
            return;
        }
        let mut message = vec![0; length];
        if reader.read_exact(&mut message).await.is_err() {
            return;
        }
        // Other channels carry sound.
        if descriptor.channel == u32::MAX && messages.send(message).await.is_err() {
            return;
        }
    }
}

/// The devices as the server has them.
struct State {
    audio: Audio,
    /// The volume of every channel, to keep their balance.
    channels: Vec<(AudioTarget, ChannelVolume)>,
    /// What the server knows the devices by.
    names: HashMap<u32, CString>,
    input_names: HashMap<u32, CString>,
}

impl State {
    async fn read(server: &mut Server) -> Result<Self> {
        let defaults: ServerInfo = server.ask(Command::GetServerInfo).await?;
        let sinks: Vec<SinkInfo> = server.ask(Command::GetSinkInfoList).await?;
        let sources: Vec<SourceInfo> = server.ask(Command::GetSourceInfoList).await?;
        let streams: Vec<SinkInputInfo> = server.ask(Command::GetSinkInputInfoList).await?;
        Ok(Self::from_lists(&defaults, sinks, sources, streams))
    }

    fn from_lists(
        defaults: &ServerInfo,
        sinks: Vec<SinkInfo>,
        mut sources: Vec<SourceInfo>,
        mut streams: Vec<SinkInputInfo>,
    ) -> Self {
        // Every output can also be recorded; those are no microphones.
        sources.retain(|source| source.monitor_of_sink_index.is_none());
        streams.retain(|stream| stream.has_volume);

        let mut channels = Vec::new();
        let mut volume = |target, volume: ChannelVolume| {
            channels.push((target, volume));
            loudest(&volume)
        };
        let outputs = sinks
            .iter()
            .map(|sink| {
                let target = AudioTarget::Output(sink.index);
                AudioItem {
                    target,
                    name: text(sink.description.as_deref().unwrap_or(&sink.name)),
                    detail: String::new(),
                    icon: None,
                    volume: volume(target, sink.cvolume),
                    is_muted: sink.muted,
                    is_default: defaults.default_sink_name.as_ref() == Some(&sink.name),
                }
            })
            .collect();
        let inputs = sources
            .iter()
            .map(|source| {
                let target = AudioTarget::Input(source.index);
                AudioItem {
                    target,
                    name: text(source.description.as_deref().unwrap_or(&source.name)),
                    detail: String::new(),
                    icon: None,
                    volume: volume(target, source.cvolume),
                    is_muted: source.muted,
                    is_default: defaults.default_source_name.as_ref() == Some(&source.name),
                }
            })
            .collect();
        let streams = streams
            .iter()
            .map(|stream| {
                let target = AudioTarget::Stream(stream.index);
                let prop = |prop| property(&stream.props, prop);
                let title = text(&stream.name);
                let name = prop(Prop::ApplicationName).unwrap_or_else(|| title.clone());
                AudioItem {
                    target,
                    detail: if title == name { String::new() } else { title },
                    name,
                    icon: prop(Prop::ApplicationIconName)
                        .or_else(|| prop(Prop::ApplicationProcessBinary)),
                    volume: volume(target, stream.cvolume),
                    is_muted: stream.muted,
                    is_default: false,
                }
            })
            .collect();
        Self {
            audio: Audio {
                outputs,
                inputs,
                streams,
            },
            channels,
            names: sinks.into_iter().map(|s| (s.index, s.name)).collect(),
            input_names: sources.into_iter().map(|s| (s.index, s.name)).collect(),
        }
    }

    /// The server's word for `command`; `None` for what is not there.
    fn request(&self, command: &AudioCommand) -> Option<Command> {
        let target = command.target;
        Some(match command.change {
            AudioChange::Volume(volume) => {
                let (_, now) = self.channels.iter().find(|(known, _)| *known == target)?;
                let volume = scaled(now, volume);
                let device = |index| SetDeviceVolumeParams {
                    device_index: Some(index),
                    device_name: None,
                    volume,
                };
                match target {
                    AudioTarget::Output(index) => Command::SetSinkVolume(device(index)),
                    AudioTarget::Input(index) => Command::SetSourceVolume(device(index)),
                    AudioTarget::Stream(index) => {
                        Command::SetSinkInputVolume(SetStreamVolumeParams { index, volume })
                    }
                }
            }
            AudioChange::Mute(mute) => {
                let device = |index| SetDeviceMuteParams {
                    device_index: Some(index),
                    device_name: None,
                    mute,
                };
                match target {
                    AudioTarget::Output(index) => Command::SetSinkMute(device(index)),
                    AudioTarget::Input(index) => Command::SetSourceMute(device(index)),
                    AudioTarget::Stream(index) => {
                        Command::SetSinkInputMute(SetStreamMuteParams { index, mute })
                    }
                }
            }
            AudioChange::Use => match target {
                AudioTarget::Output(index) => {
                    Command::SetDefaultSink(self.names.get(&index)?.clone())
                }
                AudioTarget::Input(index) => {
                    Command::SetDefaultSource(self.input_names.get(&index)?.clone())
                }
                AudioTarget::Stream(_) => return None,
            },
        })
    }
}

fn text(name: &CStr) -> String {
    name.to_string_lossy().into_owned()
}

fn property(props: &Props, prop: Prop) -> Option<String> {
    let value = CStr::from_bytes_until_nul(props.get(prop)?).ok()?;
    Some(text(value)).filter(|value| !value.is_empty())
}

fn loudest(channels: &ChannelVolume) -> f32 {
    let loudest = channels.channels().iter().map(Volume::as_u32).max();
    loudest.unwrap_or(0) as f32 / Volume::NORM.as_u32() as f32
}

/// `channels` with the loudest at `volume` and the others in proportion.
fn scaled(channels: &ChannelVolume, volume: f32) -> ChannelVolume {
    let to = volume.max(0.0) * Volume::NORM.as_u32() as f32;
    let from = loudest(channels) * Volume::NORM.as_u32() as f32;
    let mut scaled = ChannelVolume::empty();
    for channel in channels.channels() {
        let share = if from > 0.0 {
            channel.as_u32() as f32 / from
        } else {
            1.0
        };
        scaled.push(Volume::from_u32_clamped((to * share).round() as u32));
    }
    scaled
}

#[cfg(test)]
mod tests {
    use super::*;

    fn channels(volumes: &[f32]) -> ChannelVolume {
        let mut channels = ChannelVolume::empty();
        for volume in volumes {
            channels.push(Volume::from_u32_clamped(
                (volume * Volume::NORM.as_u32() as f32) as u32,
            ));
        }
        channels
    }

    fn state() -> State {
        let sink = |index, name: &CStr| SinkInfo {
            index,
            name: name.into(),
            cvolume: channels(&[0.5, 0.25]),
            ..SinkInfo::default()
        };
        let source = |index, monitor| SourceInfo {
            index,
            monitor_of_sink_index: monitor,
            ..SourceInfo::default()
        };
        State::from_lists(
            &ServerInfo {
                default_sink_name: Some(c"b".into()),
                ..ServerInfo::default()
            },
            vec![sink(1, c"a"), sink(2, c"b")],
            vec![source(5, Some(1)), source(6, None)],
            vec![],
        )
    }

    #[test]
    fn devices_are_told_apart_from_recordings_of_outputs() {
        let audio = state().audio;
        assert_eq!(audio.output().unwrap().target, AudioTarget::Output(2));
        assert_eq!(audio.output().unwrap().volume, 0.5);
        assert_eq!(audio.inputs.len(), 1);
        assert_eq!(audio.inputs[0].target, AudioTarget::Input(6));
    }

    #[test]
    fn the_balance_stays_when_the_volume_changes() {
        assert_eq!(scaled(&channels(&[0.5, 0.25]), 1.0), channels(&[1.0, 0.5]));
        assert_eq!(scaled(&channels(&[0.0, 0.0]), 0.5), channels(&[0.5, 0.5]));
    }

    #[test]
    fn devices_are_chosen_by_name_and_gone_ones_are_not() {
        let choose = |target| {
            state().request(&AudioCommand {
                target,
                change: AudioChange::Use,
            })
        };
        assert_eq!(
            choose(AudioTarget::Output(1)),
            Some(Command::SetDefaultSink(c"a".into()))
        );
        assert_eq!(choose(AudioTarget::Output(9)), None);
    }

    #[test]
    fn only_the_last_volume_of_a_drag_counts() {
        let volume = |target, volume| AudioCommand {
            target,
            change: AudioChange::Volume(volume),
        };
        let (a, b) = (AudioTarget::Output(1), AudioTarget::Output(2));
        assert!(replaces(&volume(a, 0.2), &volume(a, 0.1)));
        assert!(!replaces(&volume(b, 0.2), &volume(a, 0.1)));
    }
}
