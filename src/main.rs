mod midi;
mod state;
mod theme;
mod tracker;

use anyhow::Result;
use crossbeam::channel::unbounded;
use crossterm::{
    event::{self, DisableMouseCapture, EnableMouseCapture, Event},
    execute,
    terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen},
};
use ratatui::{backend::CrosstermBackend, Terminal};
use std::io;
use std::sync::Arc;
use std::time::Duration;
use parking_lot::RwLock;

use midi::{MidiBackend, MidiMessage};
use state::{Pattern, Transport};
use tracker::TrackerApp;

fn main() -> Result<()> {
    // Find and connect to Daisy MIDI device
    let ports = MidiBackend::list_ports()?;
    println!("Available MIDI ports:");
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

    println!("✓ Connected to MIDI device");
    println!("Starting tracker...\n");

    // Set up MIDI channel
    let (midi_tx, midi_rx) = unbounded::<MidiMessage>();

    // Spawn MIDI thread
    let midi_handle = std::thread::spawn(move || {
        while let Ok(msg) = midi_rx.recv() {
            let _ = midi_backend.send(msg);
        }
    });

    // Create pattern
    let pattern = Arc::new(RwLock::new(Pattern::default()));

    // Create transport
    let (transport, control_rx) = Transport::new(pattern.clone(), midi_tx.clone());
    let transport_clone = transport.clone();
    let _transport_handle = transport_clone.spawn(control_rx);

    // Setup terminal
    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen, EnableMouseCapture)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    // Create app
    let mut app = TrackerApp::new(pattern, transport, midi_tx);

    // Main loop
    let result = run_app(&mut terminal, &mut app);

    // Cleanup
    disable_raw_mode()?;
    execute!(
        terminal.backend_mut(),
        LeaveAlternateScreen,
        DisableMouseCapture
    )?;
    terminal.show_cursor()?;

    result
}

fn run_app(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    app: &mut TrackerApp,
) -> Result<()> {
    loop {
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
