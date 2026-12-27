//! DDC/CI: what monitors understand over the wires of their cable.

use std::io;
use std::thread::sleep;
use std::time::Duration;

/// Who is asked and who asks, in the first byte of a message.
const TO_MONITOR: u8 = 0x6e;
const FROM_HOST: u8 = 0x51;
/// What checksums of answers begin with, although it is sent by nobody.
const TO_HOST: u8 = 0x50;

const GET: u8 = 0x01;
const GET_ANSWER: u8 = 0x02;
const SET: u8 = 0x03;
/// The feature that is the brightness.
const BRIGHTNESS: u8 = 0x10;

/// Monitors need this long before they answer, and after they were told something.
const REST: Duration = Duration::from_millis(50);
/// Answers get lost or garbled now and then.
const TRIES: usize = 4;

/// The two directions of the wire to a monitor.
pub trait Wire {
    fn write(&mut self, message: &[u8]) -> io::Result<()>;
    fn read(&mut self, answer: &mut [u8]) -> io::Result<()>;
}

/// How bright a monitor is, in its own steps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Brightness {
    pub now: u16,
    pub most: u16,
}

impl Brightness {
    pub fn level(self) -> f32 {
        f32::from(self.now) / f32::from(self.most)
    }

    /// The step nearest to `level`. Never none: some monitors go dark.
    pub fn at(self, level: f32) -> u16 {
        let step = (f32::from(self.most) * level.clamp(0.0, 1.0)).round() as u16;
        step.max(1)
    }
}

pub fn read(wire: &mut impl Wire) -> io::Result<Brightness> {
    let mut last = io::Error::other("no answer");
    for _ in 0..TRIES {
        // Where there is no monitor nobody takes the question.
        wire.write(&message(&[GET, BRIGHTNESS]))?;
        sleep(REST);
        let mut answer = [0; 11];
        match wire.read(&mut answer).and_then(|()| parse(&answer)) {
            Ok(brightness) => return Ok(brightness),
            Err(error) => last = error,
        }
        sleep(REST);
    }
    Err(last)
}

pub fn write(wire: &mut impl Wire, step: u16) -> io::Result<()> {
    let [high, low] = step.to_be_bytes();
    let message = message(&[SET, BRIGHTNESS, high, low]);
    let mut done = wire.write(&message);
    for _ in 1..TRIES {
        if done.is_ok() {
            break;
        }
        sleep(REST);
        done = wire.write(&message);
    }
    sleep(REST);
    done
}

/// `body` with its length before it and its checksum after it.
fn message(body: &[u8]) -> Vec<u8> {
    let mut message = vec![FROM_HOST, 0x80 | body.len() as u8];
    message.extend(body);
    message.push(checksum(TO_MONITOR, &message));
    message
}

fn checksum(start: u8, bytes: &[u8]) -> u8 {
    bytes.iter().fold(start, |sum, byte| sum ^ byte)
}

fn parse(answer: &[u8; 11]) -> io::Result<Brightness> {
    let [
        TO_MONITOR,
        0x88,
        GET_ANSWER,
        // It knows the feature.
        0,
        BRIGHTNESS,
        _kind,
        most_high,
        most_low,
        now_high,
        now_low,
        sum,
    ] = *answer
    else {
        return Err(io::Error::other("not an answer to the question"));
    };
    if sum != checksum(TO_HOST, &answer[..10]) {
        return Err(io::Error::other("the answer is garbled"));
    }
    let most = u16::from_be_bytes([most_high, most_low]);
    if most == 0 {
        return Err(io::Error::other("its brightness cannot be changed"));
    }
    Ok(Brightness {
        now: u16::from_be_bytes([now_high, now_low]).min(most),
        most,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Keeps its brightness like a monitor, and garbles its first answers.
    struct Monitor {
        now: u16,
        garbled: usize,
        asked: bool,
    }

    impl Wire for Monitor {
        fn write(&mut self, message: &[u8]) -> io::Result<()> {
            assert_eq!(checksum(TO_MONITOR, message), 0);
            match message[2..message.len() - 1] {
                [GET, BRIGHTNESS] => self.asked = true,
                [SET, BRIGHTNESS, high, low] => self.now = u16::from_be_bytes([high, low]),
                _ => return Err(io::Error::other("unknown")),
            }
            Ok(())
        }

        fn read(&mut self, answer: &mut [u8]) -> io::Result<()> {
            assert!(std::mem::take(&mut self.asked));
            let [high, low] = self.now.to_be_bytes();
            answer.copy_from_slice(&[0x6e, 0x88, 2, 0, 0x10, 0, 0, 200, high, low, 0]);
            answer[10] = checksum(TO_HOST, &answer[..10]);
            if self.garbled > 0 {
                self.garbled -= 1;
                answer[9] ^= 1;
            }
            Ok(())
        }
    }

    #[test]
    fn a_monitor_is_read_and_set_even_if_answers_get_garbled() {
        let mut monitor = Monitor {
            now: 160,
            garbled: 2,
            asked: false,
        };
        let brightness = read(&mut monitor).unwrap();
        assert_eq!((brightness.now, brightness.most), (160, 200));
        assert_eq!(brightness.level(), 0.8);
        write(&mut monitor, brightness.at(0.5)).unwrap();
        assert_eq!(read(&mut monitor).unwrap().now, 100);

        monitor.garbled = TRIES;
        assert!(read(&mut monitor).is_err());
    }

    #[test]
    fn messages_are_those_monitors_know() {
        assert_eq!(message(&[GET, BRIGHTNESS]), [0x51, 0x82, 0x01, 0x10, 0xac]);
    }

    #[test]
    fn a_monitor_never_goes_dark() {
        let brightness = Brightness { now: 1, most: 100 };
        assert_eq!(brightness.at(0.0), 1);
        assert_eq!(brightness.at(1.5), 100);
    }
}
