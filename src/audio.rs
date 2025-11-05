use anyhow::Result;
use crossbeam_queue::SegQueue;
use midi_fundsp::io::{start_output_thread, Speaker, SynthMsg};
use midi_fundsp::sound_builders::ProgramTable;
use std::sync::{Arc, Mutex};

use crate::synth;

// Re-export MIDI message type for use elsewhere
pub use midi_msg::MidiMsg;

/// Audio backend that manages the synthesis engine
pub struct AudioBackend {
    midi_queue: Arc<SegQueue<SynthMsg>>,
}

impl AudioBackend {
    /// Start the audio output thread with the synthesizer
    pub fn start() -> Result<Self> {
        // Create sound table as a ProgramTable
        let sound_table = synth::create_program_table();
        let program_table = Arc::new(Mutex::new(sound_table));

        // Create queue for MIDI messages
        let midi_queue = Arc::new(SegQueue::new());

        // Start the audio output thread (N=10 for polyphony)
        start_output_thread::<10>(midi_queue.clone(), program_table);

        Ok(AudioBackend { midi_queue })
    }

    /// Send a MIDI message to the synthesizer
    pub fn send(&self, msg: MidiMsg) {
        self.midi_queue.push(SynthMsg {
            msg,
            speaker: Speaker::Both,
        });
    }

    /// Send a note on message
    pub fn note_on(&self, note: u8, velocity: u8) {
        use midi_msg::{ChannelVoiceMsg, MidiMsg};
        self.send(MidiMsg::ChannelVoice {
            channel: midi_msg::Channel::Ch1,
            msg: ChannelVoiceMsg::NoteOn { note, velocity },
        });
    }

    /// Send a note off message
    pub fn note_off(&self, note: u8) {
        use midi_msg::{ChannelVoiceMsg, MidiMsg};
        self.send(MidiMsg::ChannelVoice {
            channel: midi_msg::Channel::Ch1,
            msg: ChannelVoiceMsg::NoteOff {
                note,
                velocity: 64,
            },
        });
    }

    /// Send a control change message
    /// Note: Control change API in midi-msg is complex, so this is simplified
    pub fn control_change(&self, _controller: u8, _value: u8) {
        // TODO: Implement control change support if needed
        // The midi-msg crate uses an enum for control changes
    }
}

/// Helper to create the audio backend and return a sender for MidiMsg
/// Returns an error if no audio device is available
pub fn create_audio_backend() -> Result<(AudioBackend, Arc<SegQueue<MidiMsg>>)> {
    // First check if we can access audio devices AND create a stream
    // This prevents panic in the spawned thread
    use cpal::traits::{DeviceTrait, HostTrait};
    let host = cpal::default_host();
    let device = host.default_output_device()
        .ok_or_else(|| anyhow::anyhow!("No audio output device available"))?;

    // Try to get a supported config to verify we can actually use the device
    let _config = device.default_output_config()
        .map_err(|e| anyhow::anyhow!("Cannot access audio device config: {}", e))?;

    let backend = AudioBackend::start()?;
    // Create a queue that can be used to send messages to the backend
    let midi_queue = backend.midi_queue.clone();

    // Create a wrapper queue that strips the Speaker info
    let sender_queue = Arc::new(SegQueue::new());
    let sender_queue_clone = sender_queue.clone();
    let midi_queue_clone = midi_queue.clone();

    // Spawn a thread to forward messages from sender_queue to midi_queue
    std::thread::spawn(move || {
        loop {
            if let Some(msg) = sender_queue_clone.pop() {
                midi_queue_clone.push(SynthMsg {
                    msg,
                    speaker: Speaker::Both,
                });
            } else {
                std::thread::sleep(std::time::Duration::from_micros(100));
            }
        }
    });

    Ok((backend, sender_queue))
}
