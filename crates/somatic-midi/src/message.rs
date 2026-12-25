use serde::{Deserialize, Serialize};
use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MidiDirection {
    Incoming,
    Outgoing,
    Loopback,
}

impl MidiDirection {
    pub fn badge(self) -> &'static str {
        match self {
            Self::Incoming => "IN",
            Self::Outgoing => "OUT",
            Self::Loopback => "SIM",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum MidiMessage {
    NoteOn { channel: u8, note: u8, velocity: u8 },
    NoteOff { channel: u8, note: u8, velocity: u8 },
    ControlChange { channel: u8, cc: u8, value: u8 },
    ProgramChange { channel: u8, program: u8 },
    PitchBend { channel: u8, value: u16 },
    PolyAftertouch { channel: u8, note: u8, pressure: u8 },
    ChannelPressure { channel: u8, pressure: u8 },
    Clock,
    Start,
    Stop,
    Continue,
    SysEx(Vec<u8>),
    Raw(Vec<u8>),
}

impl MidiMessage {
    pub fn to_bytes(&self) -> Vec<u8> {
        match self {
            Self::NoteOff {
                channel,
                note,
                velocity,
            } => vec![
                0x80 | (channel.saturating_sub(1) & 0x0F),
                note & 0x7F,
                velocity & 0x7F,
            ],
            Self::NoteOn {
                channel,
                note,
                velocity,
            } => vec![
                0x90 | (channel.saturating_sub(1) & 0x0F),
                note & 0x7F,
                velocity & 0x7F,
            ],
            Self::PolyAftertouch {
                channel,
                note,
                pressure,
            } => vec![
                0xA0 | (channel.saturating_sub(1) & 0x0F),
                note & 0x7F,
                pressure & 0x7F,
            ],
            Self::ControlChange { channel, cc, value } => vec![
                0xB0 | (channel.saturating_sub(1) & 0x0F),
                cc & 0x7F,
                value & 0x7F,
            ],
            Self::ProgramChange { channel, program } => {
                vec![0xC0 | (channel.saturating_sub(1) & 0x0F), program & 0x7F]
            }
            Self::ChannelPressure { channel, pressure } => {
                vec![0xD0 | (channel.saturating_sub(1) & 0x0F), pressure & 0x7F]
            }
            Self::PitchBend { channel, value } => {
                let v = (*value).min(16383);
                let lsb = (v & 0x7F) as u8;
                let msb = ((v >> 7) & 0x7F) as u8;
                vec![0xE0 | (channel.saturating_sub(1) & 0x0F), lsb, msb]
            }
            Self::Clock => vec![0xF8],
            Self::Start => vec![0xFA],
            Self::Continue => vec![0xFB],
            Self::Stop => vec![0xFC],
            Self::SysEx(data) => {
                let mut out = Vec::with_capacity(data.len() + 2);
                if data.first() != Some(&0xF0) {
                    out.push(0xF0);
                }
                out.extend_from_slice(data);
                if out.last() != Some(&0xF7) {
                    out.push(0xF7);
                }
                out
            }
            Self::Raw(bytes) => bytes.clone(),
        }
    }

    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        let status = *bytes.first()?;
        if status == 0xF0 {
            return Some(Self::SysEx(bytes.to_vec()));
        }
        match status {
            0xF8 => return Some(Self::Clock),
            0xFA => return Some(Self::Start),
            0xFB => return Some(Self::Continue),
            0xFC => return Some(Self::Stop),
            _ => {}
        }
        let kind = status & 0xF0;
        let ch = (status & 0x0F) + 1;
        match kind {
            0x80 if bytes.len() >= 3 => Some(Self::NoteOff {
                channel: ch,
                note: bytes[1] & 0x7F,
                velocity: bytes[2] & 0x7F,
            }),
            0x90 if bytes.len() >= 3 => {
                let vel = bytes[2] & 0x7F;
                if vel == 0 {
                    Some(Self::NoteOff {
                        channel: ch,
                        note: bytes[1] & 0x7F,
                        velocity: 0,
                    })
                } else {
                    Some(Self::NoteOn {
                        channel: ch,
                        note: bytes[1] & 0x7F,
                        velocity: vel,
                    })
                }
            }
            0xA0 if bytes.len() >= 3 => Some(Self::PolyAftertouch {
                channel: ch,
                note: bytes[1] & 0x7F,
                pressure: bytes[2] & 0x7F,
            }),
            0xB0 if bytes.len() >= 3 => Some(Self::ControlChange {
                channel: ch,
                cc: bytes[1] & 0x7F,
                value: bytes[2] & 0x7F,
            }),
            0xC0 if bytes.len() >= 2 => Some(Self::ProgramChange {
                channel: ch,
                program: bytes[1] & 0x7F,
            }),
            0xD0 if bytes.len() >= 2 => Some(Self::ChannelPressure {
                channel: ch,
                pressure: bytes[1] & 0x7F,
            }),
            0xE0 if bytes.len() >= 3 => {
                let value = ((bytes[2] as u16 & 0x7F) << 7) | (bytes[1] as u16 & 0x7F);
                Some(Self::PitchBend { channel: ch, value })
            }
            _ => Some(Self::Raw(bytes.to_vec())),
        }
    }

    pub fn hex_string(&self) -> String {
        self.to_bytes()
            .iter()
            .map(|b| format!("{b:02X}"))
            .collect::<Vec<_>>()
            .join(" ")
    }

    pub fn channel(&self) -> Option<u8> {
        match self {
            Self::NoteOn { channel, .. }
            | Self::NoteOff { channel, .. }
            | Self::ControlChange { channel, .. }
            | Self::ProgramChange { channel, .. }
            | Self::PitchBend { channel, .. }
            | Self::PolyAftertouch { channel, .. }
            | Self::ChannelPressure { channel, .. } => Some(*channel),
            _ => None,
        }
    }
}

impl fmt::Display for MidiMessage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoteOn {
                channel,
                note,
                velocity,
            } => write!(
                f,
                "Ch{:02} Note On  {:>3} ({:<3}) vel={}",
                channel,
                note,
                note_name(*note),
                velocity
            ),
            Self::NoteOff {
                channel,
                note,
                velocity,
            } => write!(
                f,
                "Ch{:02} Note Off {:>3} ({:<3}) vel={}",
                channel,
                note,
                note_name(*note),
                velocity
            ),
            Self::ControlChange { channel, cc, value } => {
                write!(f, "Ch{:02} CC {:>3} = {:>3}", channel, cc, value)
            }
            Self::ProgramChange { channel, program } => {
                write!(f, "Ch{:02} Prog Change {}", channel, program)
            }
            Self::PitchBend { channel, value } => {
                write!(f, "Ch{:02} Pitch Bend {}", channel, value)
            }
            Self::PolyAftertouch {
                channel,
                note,
                pressure,
            } => write!(f, "Ch{:02} Poly AT {:>3} = {}", channel, note, pressure),
            Self::ChannelPressure { channel, pressure } => {
                write!(f, "Ch{:02} Chan Pressure = {}", channel, pressure)
            }
            Self::Clock => write!(f, "MIDI Clock"),
            Self::Start => write!(f, "Transport Start"),
            Self::Stop => write!(f, "Transport Stop"),
            Self::Continue => write!(f, "Transport Continue"),
            Self::SysEx(data) => write!(f, "SysEx ({} bytes)", data.len()),
            Self::Raw(data) => write!(f, "Raw ({} bytes)", data.len()),
        }
    }
}

pub fn note_name(note: u8) -> String {
    const NAMES: [&str; 12] = [
        "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
    ];
    let octave = (note as i32 / 12) - 1;
    let pitch = NAMES[(note % 12) as usize];
    format!("{pitch}{octave}")
}
