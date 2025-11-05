use midir::{MidiInput, MidiInputConnection, MidiInputPort, Ignore};
use anyhow::{Context, Result};
use crossbeam::channel::{Receiver, unbounded};

/// Represents a captured MIDI event from input
#[derive(Debug, Clone, Copy)]
pub struct MidiEvent {
    pub note: u8,
    pub velocity: u8,
    pub is_note_on: bool,
}

impl MidiEvent {
    /// Parse MIDI bytes into an event
    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        if bytes.len() < 3 {
            return None;
        }

        let status = bytes[0] & 0xF0;
        let note = bytes[1];
        let velocity = bytes[2];

        match status {
            0x90 if velocity > 0 => Some(MidiEvent {
                note,
                velocity,
                is_note_on: true,
            }),
            0x80 | 0x90 => Some(MidiEvent {
                note,
                velocity: 0,
                is_note_on: false,
            }),
            _ => None,
        }
    }
}

/// MIDI input handler
pub struct MidiInputHandler {
    #[allow(dead_code)]
    connection: MidiInputConnection<()>,
}

impl MidiInputHandler {
    /// List available MIDI input ports
    pub fn list_ports() -> Result<Vec<(usize, String)>> {
        let midi_in = MidiInput::new("daisy-tracker-list-input")
            .context("Failed to create MIDI input")?;

        let ports = midi_in.ports();
        let port_names: Vec<(usize, String)> = ports
            .iter()
            .enumerate()
            .filter_map(|(i, p)| {
                midi_in.port_name(p).ok().map(|name| (i, name))
            })
            .collect();

        Ok(port_names)
    }

    /// Find a MIDI input port by index
    pub fn find_port(port_index: usize) -> Result<Option<MidiInputPort>> {
        let midi_in = MidiInput::new("daisy-tracker-find-input")
            .context("Failed to create MIDI input")?;

        let ports = midi_in.ports();
        Ok(ports.get(port_index).cloned())
    }

    /// Connect to a MIDI input port and return a channel for events
    pub fn connect(port_index: usize) -> Result<(Self, Receiver<MidiEvent>)> {
        let midi_in = MidiInput::new("daisy-tracker-input")
            .context("Failed to create MIDI input")?;

        // Don't ignore any messages
        let mut midi_in = midi_in;
        midi_in.ignore(Ignore::None);

        let ports = midi_in.ports();
        let port = ports.get(port_index)
            .context("Invalid port index")?;

        let (tx, rx) = unbounded::<MidiEvent>();

        let connection = midi_in
            .connect(
                port,
                "daisy-tracker-input",
                move |_timestamp, message, _| {
                    if let Some(event) = MidiEvent::from_bytes(message) {
                        let _ = tx.send(event);
                    }
                },
                (),
            )
            .map_err(|e| anyhow::anyhow!("Failed to connect to MIDI input: {:?}", e))?;

        Ok((Self { connection }, rx))
    }

    /// Try to connect to first available MIDI input
    pub fn connect_first() -> Result<(Self, Receiver<MidiEvent>)> {
        let ports = Self::list_ports()?;
        if ports.is_empty() {
            anyhow::bail!("No MIDI input devices found");
        }
        Self::connect(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_midi_event_parsing() {
        // Note On (C4, velocity 100)
        let event = MidiEvent::from_bytes(&[0x90, 60, 100]);
        assert!(event.is_some());
        let event = event.unwrap();
        assert_eq!(event.note, 60);
        assert_eq!(event.velocity, 100);
        assert!(event.is_note_on);

        // Note Off (C4)
        let event = MidiEvent::from_bytes(&[0x80, 60, 0]);
        assert!(event.is_some());
        let event = event.unwrap();
        assert_eq!(event.note, 60);
        assert!(!event.is_note_on);

        // Note On with velocity 0 (treated as Note Off)
        let event = MidiEvent::from_bytes(&[0x90, 60, 0]);
        assert!(event.is_some());
        let event = event.unwrap();
        assert!(!event.is_note_on);
    }

    #[test]
    fn test_list_ports() {
        // This will fail in CI without MIDI devices, but useful for local testing
        let result = MidiInputHandler::list_ports();
        assert!(result.is_ok());
    }
}
