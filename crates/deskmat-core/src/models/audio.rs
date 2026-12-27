//! Sound devices, and the applications that play on them.

/// What has a volume.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioTarget {
    /// A device that plays.
    Output(u32),
    /// A device that records.
    Input(u32),
    /// What an application plays.
    Stream(u32),
}

/// Something with a volume.
#[derive(Debug, Clone, PartialEq)]
pub struct AudioItem {
    pub target: AudioTarget,
    pub name: String,
    /// What a stream plays.
    pub detail: String,
    pub icon: Option<String>,
    /// 1 is full; it can be more.
    pub volume: f32,
    pub is_muted: bool,
    /// The device in use.
    pub is_default: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Audio {
    pub outputs: Vec<AudioItem>,
    pub inputs: Vec<AudioItem>,
    pub streams: Vec<AudioItem>,
}

impl Audio {
    /// The device sound plays on.
    pub fn output(&self) -> Option<&AudioItem> {
        self.outputs.iter().find(|item| item.is_default)
    }

    /// The device sound is recorded from.
    pub fn input(&self) -> Option<&AudioItem> {
        self.inputs.iter().find(|item| item.is_default)
    }

    /// Do to this picture of the devices what `command` does to them.
    pub fn apply(&mut self, command: &AudioCommand) {
        let items = match command.target {
            AudioTarget::Output(_) => &mut self.outputs,
            AudioTarget::Input(_) => &mut self.inputs,
            AudioTarget::Stream(_) => &mut self.streams,
        };
        for item in items {
            let is_meant = item.target == command.target;
            match command.change {
                AudioChange::Volume(volume) if is_meant => item.volume = volume,
                AudioChange::Mute(mute) if is_meant => item.is_muted = mute,
                AudioChange::Use => item.is_default = is_meant,
                _ => {}
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AudioCommand {
    pub target: AudioTarget,
    pub change: AudioChange,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum AudioChange {
    Volume(f32),
    Mute(bool),
    /// Use this device from now on.
    Use,
}
