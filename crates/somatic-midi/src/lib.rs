pub mod manager;
pub mod message;

pub use manager::*;
pub use message::*;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn midi_message_roundtrip_encoding() {
        let cases = vec![
            MidiMessage::NoteOn {
                channel: 10,
                note: 36,
                velocity: 112,
            },
            MidiMessage::ControlChange {
                channel: 1,
                cc: 74,
                value: 64,
            },
            MidiMessage::PitchBend {
                channel: 3,
                value: 8192,
            },
            MidiMessage::ProgramChange {
                channel: 2,
                program: 5,
            },
            MidiMessage::SysEx(vec![0xF0, 0x7D, 0x01, 0x02, 0xF7]),
        ];

        for msg in cases {
            let bytes = msg.to_bytes();
            let decoded = MidiMessage::from_bytes(&bytes).expect("decode midi bytes");
            assert_eq!(msg, decoded);
        }
    }

    #[test]
    fn virtual_loopback_routes_sent_messages_to_incoming_monitor() {
        let mut mgr = MidiManager::new();
        mgr.send(MidiMessage::ControlChange {
            channel: 1,
            cc: 16,
            value: 99,
        })
        .expect("send loopback");

        let received = mgr.poll_incoming();
        assert_eq!(received.len(), 1);
        assert_eq!(received[0].raw_hex, "B0 10 63");
        assert!(mgr.log_entries().len() >= 2);
    }
}
