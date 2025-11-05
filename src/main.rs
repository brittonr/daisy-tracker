mod audio;
mod midi;
mod state;
mod synth;
mod tracker;

use anyhow::Result;
use crossbeam::channel::unbounded;
use crossterm::{
    event::{self, Event},
    execute,
    terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen},
};
use ratatui::{backend::CrosstermBackend, Terminal};
use std::io;
use std::sync::Arc;
use std::time::Duration;
use parking_lot::RwLock;

use midi::{MidiBackend, MidiMessage, MidiInputHandler};
use state::{Pattern, Transport};
use tracker::TrackerApp;

fn main() -> Result<()> {
    // Find and connect to Daisy MIDI device
    let ports = MidiBackend::list_ports()?;
    println!("Available MIDI output ports:");
    for (i, name) in &ports {
        println!("  [{}] {}", i, name);
    }
    println!();

    let mut midi_backend = MidiBackend::connect_daisy()
        .or_else(|_| {
            println!("Auto-detection failed. Using first available port...");
            let midi_out = midir::MidiOutput::new("daisy-tracker")?;
            let ports = midi_out.ports();
            if ports.is_empty() {
                anyhow::bail!("No MIDI ports available");
            }
            MidiBackend::connect(&ports[0])
        })?;

    println!("✓ Connected to MIDI output device");

    // Try to set up MIDI input (optional)
    let midi_input_rx = match MidiInputHandler::list_ports() {
        Ok(input_ports) if !input_ports.is_empty() => {
            println!("\nAvailable MIDI input ports:");
            for (i, name) in &input_ports {
                println!("  [{}] {}", i, name);
            }
            match MidiInputHandler::connect(0) {
                Ok((_handler, rx)) => {
                    println!("✓ Connected to MIDI input: {}", input_ports[0].1);
                    Some(rx)
                }
                Err(e) => {
                    println!("⚠ Failed to connect MIDI input: {}", e);
                    None
                }
            }
        }
        _ => {
            println!("⚠ No MIDI input devices found");
            None
        }
    };

    println!("Starting tracker...\n");

    // Set up MIDI output channel
    let (midi_tx, midi_rx) = unbounded::<MidiMessage>();

    // Spawn MIDI output thread
    let _midi_handle = std::thread::spawn(move || {
        while let Ok(msg) = midi_rx.recv() {
            let _ = midi_backend.send(msg);
        }
    });

    // TEMPORARILY DISABLED: Audio synthesis causing crashes in headless environment
    // Try to start audio backend with synthesis engine (optional)
    let synth_midi_tx = None;
    println!("⚠ Audio synthesis disabled (headless mode)");
    println!("  (Tracker will work without audio - MIDI output still available)");

    // let synth_midi_tx = match audio::create_audio_backend() {
    //     Ok((_audio_backend, tx)) => {
    //         println!("✓ Started audio synthesis engine");
    //
    //         // Route MIDI input to synthesis (if available)
    //         if let Some(ref midi_input_rx) = midi_input_rx {
    //             let synth_tx_clone = tx.clone();
    //             let midi_input_rx_clone = midi_input_rx.clone();
    //             std::thread::spawn(move || {
    //                 use midi_msg::{ChannelVoiceMsg, MidiMsg, Channel};
    //                 while let Ok(event) = midi_input_rx_clone.recv() {
    //                     // Convert from MidiEvent to midi_msg MidiMsg
    //                     let synth_msg = if event.is_note_on {
    //                         MidiMsg::ChannelVoice {
    //                             channel: Channel::Ch1,
    //                             msg: ChannelVoiceMsg::NoteOn {
    //                                 note: event.note,
    //                                 velocity: event.velocity,
    //                             },
    //                         }
    //                     } else {
    //                         MidiMsg::ChannelVoice {
    //                             channel: Channel::Ch1,
    //                             msg: ChannelVoiceMsg::NoteOff {
    //                                 note: event.note,
    //                                 velocity: 64,
    //                             },
    //                         }
    //                     };
    //                     synth_tx_clone.push(synth_msg);
    //                 }
    //             });
    //         }
    //
    //         Some(tx)
    //     }
    //     Err(e) => {
    //         println!("⚠ Audio synthesis unavailable: {}", e);
    //         println!("  (Tracker will work without audio - MIDI output still available)");
    //         None
    //     }
    // };

    // Create pattern
    println!("DEBUG: Creating pattern...");
    let pattern = Arc::new(RwLock::new(Pattern::default()));

    // Create transport with both MIDI output and synthesis (if available)
    println!("DEBUG: Creating transport...");
    let (transport, control_rx) = Transport::new(
        pattern.clone(),
        midi_tx.clone(),
        synth_midi_tx,
    );
    println!("DEBUG: Spawning transport thread...");
    let transport_clone = transport.clone();
    let _transport_handle = transport_clone.spawn(control_rx);

    // Setup terminal
    println!("DEBUG: Setting up terminal...");
    enable_raw_mode()?;
    println!("DEBUG: Raw mode enabled");
    let mut stdout = io::stdout();
    println!("DEBUG: Got stdout");
    execute!(stdout, EnterAlternateScreen)?;
    println!("DEBUG: Entered alternate screen");
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;
    println!("DEBUG: Terminal created");

    // Create app
    let mut app = TrackerApp::new(pattern, transport, midi_tx);

    // Set up MIDI input if available
    if let Some(rx) = midi_input_rx {
        app.set_midi_input(rx);
    }

    // Main loop
    let result = run_app(&mut terminal, &mut app);

    // Cleanup
    disable_raw_mode()?;
    execute!(
        terminal.backend_mut(),
        LeaveAlternateScreen
    )?;
    terminal.show_cursor()?;

    result
}

fn run_app(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    app: &mut TrackerApp,
) -> Result<()> {
    loop {
        // Process any incoming MIDI events
        app.process_midi_input();

        terminal.draw(|f| app.render(f))?;

        if event::poll(Duration::from_millis(50))? {
            if let Event::Key(key) = event::read()? {
                if app.handle_key(key)? {
                    // App requested quit
                    break;
                }
            }
        }
    }

    Ok(())
}
