use midi_fundsp::sound_builders::ProgramTable;
use midi_fundsp::{SharedMidiState, SynthFunc};
use fundsp::hacker::*;
use std::sync::Arc;

// Helper functions to create synth sounds
// These create simple waveforms that midi_fundsp will handle frequency tracking for
fn sine_synth(_state: &SharedMidiState) -> Box<dyn AudioUnit> {
    // Simple sine wave with volume control - use Net wrapper
    Box::new(Net::wrap(Box::new(sine() * 0.3)))
}

fn saw_synth(_state: &SharedMidiState) -> Box<dyn AudioUnit> {
    // Sawtooth wave
    Box::new(Net::wrap(Box::new(saw() * 0.3)))
}

fn square_synth(_state: &SharedMidiState) -> Box<dyn AudioUnit> {
    // Square wave
    Box::new(Net::wrap(Box::new(square() * 0.3)))
}

fn triangle_synth(_state: &SharedMidiState) -> Box<dyn AudioUnit> {
    // Triangle wave
    Box::new(Net::wrap(Box::new(triangle() * 0.3)))
}

fn bass_synth(_state: &SharedMidiState) -> Box<dyn AudioUnit> {
    // Low-pass filtered saw for bass
    Box::new(Net::wrap(Box::new(saw() >> lowpass_hz(800.0, 1.0) * 0.3)))
}

fn lead_synth(_state: &SharedMidiState) -> Box<dyn AudioUnit> {
    // High-pass filtered square for lead
    Box::new(Net::wrap(Box::new(square() >> highpass_hz(600.0, 1.0) * 0.3)))
}

/// Creates a program table with basic synthesizer sounds.
/// This uses midi_fundsp's sound builder API.
pub fn create_program_table() -> ProgramTable {
    vec![
        ("Sine".to_string(), Arc::new(sine_synth) as SynthFunc),
        ("Saw".to_string(), Arc::new(saw_synth) as SynthFunc),
        ("Square".to_string(), Arc::new(square_synth) as SynthFunc),
        ("Triangle".to_string(), Arc::new(triangle_synth) as SynthFunc),
        ("Bass".to_string(), Arc::new(bass_synth) as SynthFunc),
        ("Lead".to_string(), Arc::new(lead_synth) as SynthFunc),
    ]
}

/// Get the number of available sounds in the table
pub fn sound_count() -> usize {
    6
}
