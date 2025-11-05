use midir::{MidiOutput, MidiOutputConnection, MidiOutputPort};
use anyhow::{Context, Result};
use super::message::MidiMessage;

pub struct MidiBackend {
    connection: Option<MidiOutputConnection>,
}

impl MidiBackend {
    pub fn new() -> Self {
        Self { connection: None }
    }

    /// List available MIDI output ports
    pub fn list_ports() -> Result<Vec<(usize, String)>> {
        let midi_out = MidiOutput::new("daisy-tracker-list")
            .context("Failed to create MIDI output")?;

        let ports = midi_out.ports();
        let port_names: Vec<(usize, String)> = ports
            .iter()
            .enumerate()
            .filter_map(|(i, p)| {
                midi_out.port_name(p).ok().map(|name| (i, name))
            })
            .collect();

        Ok(port_names)
    }

    /// Find Daisy device port (looks for common names)
    pub fn find_daisy_port() -> Result<Option<MidiOutputPort>> {
        let midi_out = MidiOutput::new("daisy-tracker-find")
            .context("Failed to create MIDI output")?;

        let ports = midi_out.ports();

        for port in ports.iter() {
            if let Ok(name) = midi_out.port_name(port) {
                let name_lower = name.to_lowercase();
                if name_lower.contains("microcosm")
                    || name_lower.contains("synth")
                    || name_lower.contains("granular")
                    || name_lower.contains("daisy")
                {
                    return Ok(Some(port.clone()));
                }
            }
        }

        Ok(None)
    }

    /// Connect to MIDI port
    pub fn connect(port: &MidiOutputPort) -> Result<Self> {
        let midi_out = MidiOutput::new("daisy-tracker")
            .context("Failed to create MIDI output")?;

        let connection = midi_out
            .connect(port, "daisy-tracker-out")
            .map_err(|e| anyhow::anyhow!("Failed to connect to MIDI port: {:?}", e))?;

        Ok(Self {
            connection: Some(connection),
        })
    }

    /// Connect to first Daisy device found
    pub fn connect_daisy() -> Result<Self> {
        let port = Self::find_daisy_port()?
            .context("No Daisy device found")?;

        Self::connect(&port)
    }

    /// Send a MIDI message
    pub fn send(&mut self, msg: MidiMessage) -> Result<()> {
        if let Some(ref mut conn) = self.connection {
            let bytes = msg.to_bytes();
            conn.send(&bytes)
                .context("Failed to send MIDI message")?;
        }
        Ok(())
    }

    /// Send a chord (multiple notes simultaneously)
    pub fn send_chord(&mut self, notes: &[u8], velocity: u8) -> Result<()> {
        for &note in notes {
            self.send(MidiMessage::NoteOn { note, velocity })?;
        }
        Ok(())
    }

    /// Send all notes off (panic button)
    pub fn all_notes_off(&mut self) -> Result<()> {
        self.send(MidiMessage::ControlChange {
            controller: 123,
            value: 0,
        })
    }

    /// Check if connected
    pub fn is_connected(&self) -> bool {
        self.connection.is_some()
    }
}

impl Drop for MidiBackend {
    fn drop(&mut self) {
        // Send all notes off when backend is dropped
        let _ = self.all_notes_off();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_list_ports() {
        // This will fail in CI without MIDI devices, but useful for local testing
        let result = MidiBackend::list_ports();
        assert!(result.is_ok());
    }
}
