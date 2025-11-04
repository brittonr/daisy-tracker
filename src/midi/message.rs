/// MIDI message types
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MidiMessage {
    NoteOn { note: u8, velocity: u8 },
    NoteOff { note: u8 },
    ControlChange { controller: u8, value: u8 },
    ProgramChange { program: u8 },
}

impl MidiMessage {
    /// Convert to raw MIDI bytes (3-byte format)
    pub fn to_bytes(&self) -> Vec<u8> {
        match self {
            MidiMessage::NoteOn { note, velocity } => {
                vec![0x90, *note, *velocity]
            }
            MidiMessage::NoteOff { note } => {
                vec![0x80, *note, 0x00]
            }
            MidiMessage::ControlChange { controller, value } => {
                vec![0xB0, *controller, *value]
            }
            MidiMessage::ProgramChange { program } => {
                vec![0xC0, *program]
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_note_on() {
        let msg = MidiMessage::NoteOn { note: 60, velocity: 100 };
        assert_eq!(msg.to_bytes(), vec![0x90, 60, 100]);
    }

    #[test]
    fn test_control_change() {
        let msg = MidiMessage::ControlChange { controller: 1, value: 64 };
        assert_eq!(msg.to_bytes(), vec![0xB0, 1, 64]);
    }
}
