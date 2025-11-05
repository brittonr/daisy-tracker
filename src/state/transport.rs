use std::sync::Arc;
use std::thread;
use std::time::{Duration as StdDuration, Instant};
use crossbeam::channel::{Sender, Receiver, unbounded};
use crossbeam_queue::SegQueue;
use parking_lot::RwLock;
use super::pattern::Pattern;
use crate::midi::MidiMessage;
use midi_msg::MidiMsg;

/// Transport state (playback position and control)
#[derive(Debug, Clone)]
pub struct TransportState {
    pub playing: bool,
    pub current_step: usize,
}

impl Default for TransportState {
    fn default() -> Self {
        Self {
            playing: false,
            current_step: 0,
        }
    }
}

/// Playback engine
#[derive(Clone)]
pub struct Transport {
    state: Arc<RwLock<TransportState>>,
    pattern: Arc<RwLock<Pattern>>,
    midi_tx: Sender<MidiMessage>,
    synth_queue: Option<Arc<SegQueue<MidiMsg>>>,
    control_tx: Sender<TransportControl>,
}

#[derive(Debug, Clone)]
pub(crate) enum TransportControl {
    Start,
    Stop,
    SetTempo(u16),
    Shutdown,
}

impl Transport {
    pub fn new(
        pattern: Arc<RwLock<Pattern>>,
        midi_tx: Sender<MidiMessage>,
        synth_queue: Option<Arc<SegQueue<MidiMsg>>>,
    ) -> (Self, Receiver<TransportControl>) {
        let (control_tx, control_rx) = unbounded();

        let transport = Self {
            state: Arc::new(RwLock::new(TransportState::default())),
            pattern,
            midi_tx,
            synth_queue,
            control_tx,
        };

        (transport, control_rx)
    }

    pub fn get_state(&self) -> TransportState {
        self.state.read().clone()
    }

    pub fn start(&self) {
        let _ = self.control_tx.send(TransportControl::Start);
    }

    pub fn stop(&self) {
        let _ = self.control_tx.send(TransportControl::Stop);
        // Also send all notes off immediately to MIDI
        let _ = self.midi_tx.send(MidiMessage::ControlChange {
            controller: 123,
            value: 0,
        });

        // Note: All notes off for synth is handled in the playback loop
    }

    pub fn toggle(&self) {
        let playing = self.state.read().playing;
        if playing {
            self.stop();
        } else {
            self.start();
        }
    }

    pub fn set_tempo(&self, tempo: u16) {
        let _ = self.control_tx.send(TransportControl::SetTempo(tempo));
    }

    pub fn shutdown(&self) {
        let _ = self.control_tx.send(TransportControl::Shutdown);
    }

    /// Spawn playback thread
    pub fn spawn(self, control_rx: Receiver<TransportControl>) -> thread::JoinHandle<()> {
        thread::spawn(move || {
            self.playback_loop(control_rx);
        })
    }

    fn playback_loop(self, control_rx: Receiver<TransportControl>) {
        let mut tempo = self.pattern.read().tempo;

        loop {
            // Check for control messages
            while let Ok(control) = control_rx.try_recv() {
                match control {
                    TransportControl::Start => {
                        self.state.write().playing = true;
                        self.state.write().current_step = 0;
                    }
                    TransportControl::Stop => {
                        self.state.write().playing = false;
                    }
                    TransportControl::SetTempo(new_tempo) => {
                        tempo = new_tempo;
                        let mut pattern = self.pattern.write();
                        pattern.tempo = tempo;
                    }
                    TransportControl::Shutdown => {
                        return;
                    }
                }
            }

            // Playback
            let playing = self.state.read().playing;
            if playing {
                let current_step = self.state.read().current_step;
                let pattern = self.pattern.read();

                if current_step < pattern.steps.len() {
                    let step = &pattern.steps[current_step];

                    // Collect active notes
                    let active_notes: Vec<u8> = step.notes.iter().copied().filter(|&n| n > 0).collect();

                    // Send all Note Ons to both MIDI and synth
                    for &note in &active_notes {
                        // Send to MIDI output
                        let _ = self.midi_tx.send(MidiMessage::NoteOn {
                            note,
                            velocity: step.velocity,
                        });

                        // Send to synth engine
                        if let Some(ref synth_queue) = self.synth_queue {
                            use midi_msg::{ChannelVoiceMsg, MidiMsg};
                            synth_queue.push(MidiMsg::ChannelVoice {
                                channel: midi_msg::Channel::Ch1,
                                msg: ChannelVoiceMsg::NoteOn {
                                    note,
                                    velocity: step.velocity,
                                },
                            });
                        }
                    }

                    // Calculate step duration based on tempo
                    let beat_duration = 60.0 / tempo as f64;
                    let step_duration = StdDuration::from_secs_f64(beat_duration);

                    // Wait for step duration
                    let start = Instant::now();
                    while start.elapsed() < step_duration {
                        // Check for control messages more frequently during wait
                        if let Ok(control) = control_rx.try_recv() {
                            match control {
                                TransportControl::Stop => {
                                    self.state.write().playing = false;
                                    // Send Note Offs immediately to both MIDI and synth
                                    for &note in &active_notes {
                                        let _ = self.midi_tx.send(MidiMessage::NoteOff { note });
                                        if let Some(ref synth_queue) = self.synth_queue {
                                            use midi_msg::{ChannelVoiceMsg, MidiMsg};
                                            synth_queue.push(MidiMsg::ChannelVoice {
                                                channel: midi_msg::Channel::Ch1,
                                                msg: ChannelVoiceMsg::NoteOff {
                                                    note,
                                                    velocity: 64,
                                                },
                                            });
                                        }
                                    }
                                    break;
                                }
                                TransportControl::Shutdown => return,
                                _ => {}
                            }
                        }

                        thread::sleep(StdDuration::from_millis(10));

                        // Check if stopped
                        if !self.state.read().playing {
                            // Send Note Offs to both MIDI and synth
                            for &note in &active_notes {
                                let _ = self.midi_tx.send(MidiMessage::NoteOff { note });
                                if let Some(ref synth_queue) = self.synth_queue {
                                    use midi_msg::{ChannelVoiceMsg, MidiMsg};
                                    synth_queue.push(MidiMsg::ChannelVoice {
                                        channel: midi_msg::Channel::Ch1,
                                        msg: ChannelVoiceMsg::NoteOff {
                                            note,
                                            velocity: 64,
                                        },
                                    });
                                }
                            }
                            break;
                        }
                    }

                    // Send Note Offs at end of step duration to both MIDI and synth
                    for &note in &active_notes {
                        let _ = self.midi_tx.send(MidiMessage::NoteOff { note });
                        if let Some(ref synth_queue) = self.synth_queue {
                            use midi_msg::{ChannelVoiceMsg, MidiMsg};
                            synth_queue.push(MidiMsg::ChannelVoice {
                                channel: midi_msg::Channel::Ch1,
                                msg: ChannelVoiceMsg::NoteOff {
                                    note,
                                    velocity: 64,
                                },
                            });
                        }
                    }

                    // Advance to next step
                    let mut state = self.state.write();
                    state.current_step = (state.current_step + 1) % pattern.steps.len();
                } else {
                    thread::sleep(StdDuration::from_millis(10));
                }
            } else {
                thread::sleep(StdDuration::from_millis(10));
            }
        }
    }
}
