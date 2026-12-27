//! The brightness of external monitors, over their cables (DDC/CI).

mod ddc;

use std::io;
use std::path::{Path, PathBuf};
use std::thread;

use anyhow::Result;
use deskmat_core::events::ShellEvent;
use deskmat_core::models::BrightnessCommand;
use i2cdev::core::I2CDevice;
use i2cdev::linux::LinuxI2CDevice;
use tokio::sync::mpsc;
use tracing::{debug, info, warn};

use ddc::{Brightness, Wire};

/// Where monitors listen.
const ADDRESS: u16 = 0x37;
const ADAPTERS: &str = "/sys/bus/i2c/devices";
/// What the class of a graphics card begins with.
const DISPLAY_CLASS: &str = "0x03";

struct Monitor {
    wire: Cable,
    brightness: Brightness,
}

struct Cable(LinuxI2CDevice);

impl Wire for Cable {
    fn write(&mut self, message: &[u8]) -> io::Result<()> {
        self.0.write(message).map_err(io::Error::other)
    }

    fn read(&mut self, answer: &mut [u8]) -> io::Result<()> {
        self.0.read(answer).map_err(io::Error::other)
    }
}

/// Report how bright the monitors are, now and when asked, and carry out
/// `commands`, until the shell goes. Monitors are slow, so this has a thread
/// of its own.
pub fn start(
    events: mpsc::Sender<ShellEvent>,
    commands: mpsc::UnboundedReceiver<BrightnessCommand>,
) -> Result<()> {
    thread::Builder::new()
        .name("brightness".into())
        .spawn(move || run(&events, commands))?;
    Ok(())
}

fn run(
    events: &mpsc::Sender<ShellEvent>,
    mut commands: mpsc::UnboundedReceiver<BrightnessCommand>,
) {
    let mut monitors = find();
    info!("{} monitors let their brightness be set", monitors.len());
    if !report(events, &monitors) {
        return;
    }
    while let Some(first) = commands.blocking_recv() {
        // Dragging asks for much more than monitors can follow: only the
        // last of each kind counts.
        let (mut set, mut read, mut look) = (None, false, false);
        let mut next = Some(first);
        while let Some(command) = next {
            match command {
                BrightnessCommand::Set(level) => set = Some(level),
                BrightnessCommand::Read => read = true,
                BrightnessCommand::Find => look = true,
            }
            next = commands.try_recv().ok();
        }

        if look {
            monitors = find();
        } else if read {
            for monitor in &mut monitors {
                match ddc::read(&mut monitor.wire) {
                    Ok(brightness) => monitor.brightness = brightness,
                    // It may be asleep.
                    Err(error) => debug!("A monitor does not tell its brightness: {error}"),
                }
            }
        }
        if let Some(level) = set {
            for monitor in &mut monitors {
                let step = monitor.brightness.at(level);
                match ddc::write(&mut monitor.wire, step) {
                    Ok(()) => monitor.brightness.now = step,
                    Err(error) => warn!("A monitor does not take its brightness: {error}"),
                }
            }
        }
        if (look || read) && !report(events, &monitors) {
            return;
        }
    }
}

/// The first one speaks for all. Whether the shell still listens.
fn report(events: &mpsc::Sender<ShellEvent>, monitors: &[Monitor]) -> bool {
    let level = monitors.first().map(|monitor| monitor.brightness.level());
    events
        .blocking_send(ShellEvent::BrightnessChanged(level))
        .is_ok()
}

fn find() -> Vec<Monitor> {
    adapters(Path::new(ADAPTERS))
        .into_iter()
        .filter_map(|path| {
            let device = LinuxI2CDevice::new(&path, ADDRESS)
                .inspect_err(|error| debug!("{} is not to be used: {error}", path.display()))
                .ok()?;
            let mut wire = Cable(device);
            let brightness = ddc::read(&mut wire)
                .inspect_err(|error| debug!("No monitor at {}: {error}", path.display()))
                .ok()?;
            Some(Monitor { wire, brightness })
        })
        .collect()
}

/// The devices of the wires that belong to a graphics card. What is on others
/// (memory, sensors) must not get messages meant for monitors.
fn adapters(dir: &Path) -> Vec<PathBuf> {
    let mut found: Vec<(u32, PathBuf)> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name();
            let number = name.to_str()?.strip_prefix("i2c-")?.parse().ok()?;
            let device = entry.path().canonicalize().ok()?;
            is_on_graphics_card(&device).then(|| (number, Path::new("/dev").join(name)))
        })
        .collect();
    found.sort();
    found.into_iter().map(|(_, path)| path).collect()
}

/// Its nearest PCI device is what it is on.
fn is_on_graphics_card(device: &Path) -> bool {
    device
        .ancestors()
        .find_map(|dir| {
            // Other kinds of devices have directories of that name.
            let class = std::fs::read_to_string(dir.join("class")).ok()?;
            Some(class.starts_with(DISPLAY_CLASS))
        })
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::symlink;

    use super::*;

    #[test]
    fn only_wires_of_graphics_cards_are_used() {
        let root = std::env::temp_dir().join(format!("deskmat-i2c-{}", std::process::id()));
        let bus = root.join("bus");
        fs::create_dir_all(&bus).unwrap();
        for (class, card, wire) in [
            ("0x0c0500", "chipset", "i2c-0"),
            ("0x030000", "gpu", "i2c-10"),
            ("0x030000", "gpu", "i2c-2"),
        ] {
            let device = root.join(card).join(wire);
            fs::create_dir_all(&device).unwrap();
            fs::write(root.join(card).join("class"), class).unwrap();
            symlink(&device, bus.join(wire)).unwrap();
        }
        let found = adapters(&bus);
        fs::remove_dir_all(&root).unwrap();
        assert_eq!(found, [Path::new("/dev/i2c-2"), Path::new("/dev/i2c-10")]);
    }
}
