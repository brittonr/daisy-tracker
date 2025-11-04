use std::sync::Arc;
use std::thread;
use std::time::{Duration as StdDuration, Instant};
use crossbeam::channel::{Sender, Receiver, unbounded};
use parking_lot::RwLock;
use super::pattern::Pattern;
use crate::midi::MidiMessage;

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
pub struct Transport {
    state: Arc<RwLock<TransportState>>,
    pattern: Arc<RwLock<Pattern>>,
    midi_tx: Sender<MidiMessage>,
    control_tx: Sender<TransportControl>,
    control_rx: Receiver<TransportControl>,
}

#[derive(Debug, Clone)]
enum TransportControl {
    Start,
    Stop,
    SetTempo(u16),
    Shutdown,
}

impl Transport {
    pub fn new(pattern: Arc<RwLock<Pattern>>, midi_tx: Sender<MidiMessage>) -> Self {
        let (control_tx, control_rx) = unbounded();

        Self {
            state: Arc::new(RwLock::new(TransportState::default())),
            pattern,
            midi_tx,
            control_tx,
            control_rx,
        }
    }

    pub fn get_state(&self) -> TransportState {
        self.state.read().clone()
    }

    pub fn start(&self) {
        let _ = self.control_tx.send(TransportControl::Start);
    }

    pub fn stop(&self) {
        let _ = self.control_tx.send(TransportControl::Stop);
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
    pub fn spawn(self) -> thread::JoinHandle<()> {
        thread::spawn(move || {
            self.playback_loop();
        })
    }

    fn playback_loop(self) {
        let mut tempo = self.pattern.read().tempo;

        loop {
            // Check for control messages
            while let Ok(control) = self.control_rx.try_recv() {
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

                    // Send all active notes in the chord
                    for &note in step.notes.iter().filter(|&&n| n > 0) {
                        let _ = self.midi_tx.send(MidiMessage::NoteOn {
                            note,
                            velocity: step.velocity,
                        });
                    }

                    // Calculate step duration based on tempo
                    let beat_duration = 60.0 / tempo as f64;
                    let step_duration = StdDuration::from_secs_f64(beat_duration);

                    // Wait for step duration
                    let start = Instant::now();
                    while start.elapsed() < step_duration {
                        thread::sleep(StdDuration::from_millis(1));

                        // Check if stopped during sleep
                        if !self.state.read().playing {
                            break;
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
