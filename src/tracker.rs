use std::sync::Arc;
use parking_lot::RwLock;
use crossbeam::channel::Sender;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{
    backend::Backend,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Cell, Paragraph, Row, Table},
    Frame,
};
use anyhow::Result;

use crate::midi::MidiMessage;
use crate::state::{Duration as NoteDuration, Pattern, Step, Transport};

const NOTE_NAMES: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];

fn note_to_name(note: u8) -> String {
    if note == 0 {
        return "---".to_string();
    }
    let octave = (note / 12) as i8 - 1;
    let name = NOTE_NAMES[(note % 12) as usize];
    format!("{}{}", name, octave)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TrackerMode {
    Normal,
    Select,
    Adjust,     // Like Helix insert - hjkl adjusts values
    Command,
}

pub struct TrackerApp {
    pattern: Arc<RwLock<Pattern>>,
    transport: Transport,
    midi_tx: Sender<MidiMessage>,

    // Cursor position
    cursor_row: usize,
    cursor_col: usize,

    // Selection (rectangular)
    selection_start_row: usize,
    selection_end_row: usize,
    selection_start_col: usize,
    selection_end_col: usize,

    // Clipboard
    clipboard: Option<Vec<Vec<CellValue>>>,

    // Mode
    mode: TrackerMode,
    command_buffer: String,

    // Status
    status_message: String,
    status_type: StatusType,
    modified: bool,

    // Settings
    current_octave: u8,

    // Effect parameters (Microcosm controls)
    cc_density: u8,      // CC1
    cc_size: u8,         // CC2
    cc_mix: u8,          // CC3
    cc_feedback: u8,     // CC4
    freeze: bool,        // CC64
    effect_mode: u8,     // CC70 (0=Granular, 32=Shimmer, 64=Glitch, 96=Clouds)

    // Which effect parameter to adjust with , and .
    selected_cc: u8,     // 1-4 for which CC to adjust
}

#[derive(Debug, Clone, Copy)]
enum CellValue {
    Note(u8),
    Velocity(u8),
    Duration(NoteDuration),
    FxParam(u8),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StatusType {
    Info,
    Success,
    Error,
}

impl TrackerApp {
    pub fn new(
        pattern: Arc<RwLock<Pattern>>,
        transport: Transport,
        midi_tx: Sender<MidiMessage>,
    ) -> Self {
        Self {
            pattern,
            transport,
            midi_tx,
            cursor_row: 0,
            cursor_col: 0,
            selection_start_row: 0,
            selection_end_row: 0,
            selection_start_col: 0,
            selection_end_col: 0,
            clipboard: None,
            mode: TrackerMode::Normal,
            command_buffer: String::new(),
            status_message: String::new(),
            status_type: StatusType::Info,
            modified: false,
            current_octave: 4,
            cc_density: 30,
            cc_size: 64,
            cc_mix: 50,
            cc_feedback: 64,
            freeze: false,
            effect_mode: 0,
            selected_cc: 3,  // Start with Mix selected (most used)
        }
    }

    pub fn render(&mut self, f: &mut Frame) {
        let chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(3),  // Header
                Constraint::Min(0),     // Matrix
                Constraint::Length(10), // Help/Status
            ])
            .split(f.area());

        self.render_header(f, chunks[0]);
        self.render_matrix(f, chunks[1]);
        self.render_footer(f, chunks[2]);
    }

    fn render_header(&self, f: &mut Frame, area: Rect) {
        let pattern = self.pattern.read();
        let transport_state = self.transport.get_state();

        let modified_mark = if self.modified { "[+] " } else { "    " };
        let mode_str = match self.mode {
            TrackerMode::Normal => "",
            TrackerMode::Select => "[SELECT]",
            TrackerMode::Adjust => "[ADJUST]",
            TrackerMode::Command => "[COMMAND]",
        };

        let status = if transport_state.playing {
            "▶ PLAYING"
        } else {
            "⏸ STOPPED"
        };

        let effect_mode_name = match self.effect_mode {
            0 => "Granular",
            32 => "Shimmer",
            64 => "Glitch",
            _ => "Clouds",
        };

        let freeze_indicator = if self.freeze { "🔒" } else { "" };

        let header_text = format!(
            "{}{}.toml | {} BPM | {} | Step {}/{} | {} Mix:{} {}",
            modified_mark,
            pattern.name,
            pattern.tempo,
            status,
            transport_state.current_step + 1,
            pattern.len(),
            effect_mode_name,
            self.cc_mix,
            freeze_indicator
        );

        let header = Paragraph::new(header_text)
            .style(Style::default().fg(Color::Cyan))
            .block(Block::default().borders(Borders::ALL).title("Daisy Tracker"));

        f.render_widget(header, area);
    }

    fn render_matrix(&mut self, f: &mut Frame, area: Rect) {
        let pattern = self.pattern.read();
        let transport_state = self.transport.get_state();

        // Column headers
        let header_cells = vec![
            Cell::from("Row"),
            Cell::from("Note1"),
            Cell::from("Note2"),
            Cell::from("Note3"),
            Cell::from("Note4"),
            Cell::from("Vel"),
            Cell::from("Dur"),
            Cell::from("FX"),
        ];
        let header = Row::new(header_cells).style(Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD));

        // Data rows
        let rows: Vec<Row> = pattern
            .steps
            .iter()
            .enumerate()
            .map(|(row_idx, step)| {
                let is_cursor_row = row_idx == self.cursor_row;
                let is_playing = row_idx == transport_state.current_step && transport_state.playing;
                let is_selected_row = self.is_row_in_selection(row_idx);

                let row_num = if is_playing {
                    format!("▶{:2}", row_idx)
                } else {
                    format!(" {:2}", row_idx)
                };

                let mut cells = vec![Cell::from(row_num)];

                // Note columns
                for col_idx in 0..4 {
                    let note = step.notes[col_idx];
                    let note_str = note_to_name(note);
                    cells.push(self.styled_cell(note_str, row_idx, col_idx, is_playing, is_selected_row));
                }

                // Velocity
                let vel_str = format!("{:3}", step.velocity);
                cells.push(self.styled_cell(vel_str, row_idx, 4, is_playing, is_selected_row));

                // Duration
                let dur_str = match step.duration {
                    NoteDuration::Eighth => "1/8",
                    NoteDuration::Quarter => "1/4",
                    NoteDuration::Half => "1/2",
                    NoteDuration::Whole => " 1 ",
                };
                cells.push(self.styled_cell(dur_str.to_string(), row_idx, 5, is_playing, is_selected_row));

                // FX
                let fx_str = if step.fx_param > 0 {
                    format!("{:3}", step.fx_param)
                } else {
                    "---".to_string()
                };
                cells.push(self.styled_cell(fx_str, row_idx, 6, is_playing, is_selected_row));

                Row::new(cells)
            })
            .collect();

        let widths = [
            Constraint::Length(4),  // Row
            Constraint::Length(6),  // Note1
            Constraint::Length(6),  // Note2
            Constraint::Length(6),  // Note3
            Constraint::Length(6),  // Note4
            Constraint::Length(5),  // Vel
            Constraint::Length(5),  // Dur
            Constraint::Length(5),  // FX
        ];

        let table = Table::new(rows, widths)
            .header(header)
            .block(Block::default().borders(Borders::ALL).title("Pattern"));

        f.render_widget(table, area);
    }

    fn styled_cell(
        &self,
        text: String,
        row_idx: usize,
        col_idx: usize,
        is_playing: bool,
        is_selected_row: bool,
    ) -> Cell {
        let is_cursor_cell = row_idx == self.cursor_row && col_idx == self.cursor_col;
        let is_selected_cell = self.is_cell_in_selection(row_idx, col_idx);

        let style = if is_cursor_cell {
            Style::default()
                .bg(Color::Yellow)
                .fg(Color::Black)
                .add_modifier(Modifier::BOLD)
        } else if is_playing {
            Style::default().fg(Color::Cyan)
        } else if is_selected_cell {
            Style::default().bg(Color::DarkGray)
        } else {
            Style::default()
        };

        Cell::from(text).style(style)
    }

    fn is_row_in_selection(&self, row: usize) -> bool {
        let start = self.selection_start_row.min(self.selection_end_row);
        let end = self.selection_start_row.max(self.selection_end_row);
        row >= start && row <= end
    }

    fn is_cell_in_selection(&self, row: usize, col: usize) -> bool {
        let row_start = self.selection_start_row.min(self.selection_end_row);
        let row_end = self.selection_start_row.max(self.selection_end_row);
        let col_start = self.selection_start_col.min(self.selection_end_col);
        let col_end = self.selection_start_col.max(self.selection_end_col);

        row >= row_start && row <= row_end && col >= col_start && col <= col_end
    }

    fn render_footer(&self, f: &mut Frame, area: Rect) {
        let footer_text = if self.mode == TrackerMode::Command {
            format!(":{}_", self.command_buffer)
        } else if !self.status_message.is_empty() {
            let prefix = match self.status_type {
                StatusType::Success => "✓",
                StatusType::Error => "✗",
                StatusType::Info => "ℹ",
            };
            format!("{} {}", prefix, self.status_message)
        } else {
            let clipboard_info = if let Some(ref clip) = self.clipboard {
                format!("📋 {}×{}", clip[0].len(), clip.len())
            } else {
                String::new()
            };

            let mode_name = match self.effect_mode {
                0 => "Granular",
                32 => "Shimmer",
                64 => "Glitch",
                _ => "Clouds",
            };

            let freeze_str = if self.freeze { "ON " } else { "OFF" };

            // Highlight selected CC parameter
            let dens_str = if self.selected_cc == 1 {
                format!("→Dens[{:3}]", self.cc_density)
            } else {
                format!(" Dens[{:3}]", self.cc_density)
            };
            let size_str = if self.selected_cc == 2 {
                format!("→Size[{:3}]", self.cc_size)
            } else {
                format!(" Size[{:3}]", self.cc_size)
            };
            let mix_str = if self.selected_cc == 3 {
                format!("→Mix[{:3}]", self.cc_mix)
            } else {
                format!(" Mix[{:3}]", self.cc_mix)
            };
            let fb_str = if self.selected_cc == 4 {
                format!("→FB[{:3}]", self.cc_feedback)
            } else {
                format!(" FB[{:3}]", self.cc_feedback)
            };

            format!(
                "Col: {} | Oct: {} | {}\n\
                FX: {} {} {} {} | f=Freeze[{}] Tab=Mode[{}]\n\
                hjkl=Nav i=Adjust Space=InsC | asdfgzxcv werty=Notes♯ | uiop=SelFX | y x/d p | V/ESC Tab :q",
                match self.cursor_col {
                    0 => "Note1",
                    1 => "Note2",
                    2 => "Note3",
                    3 => "Note4",
                    4 => "Vel",
                    5 => "Dur",
                    6 => "FX",
                    _ => "?",
                },
                self.current_octave,
                clipboard_info,
                dens_str,
                size_str,
                mix_str,
                fb_str,
                freeze_str,
                mode_name
            )
        };

        let footer_color = match self.status_type {
            StatusType::Success => Color::Green,
            StatusType::Error => Color::Red,
            StatusType::Info => Color::White,
        };

        let footer = Paragraph::new(footer_text)
            .style(Style::default().fg(footer_color))
            .block(Block::default().borders(Borders::ALL));

        f.render_widget(footer, area);
    }

    /// Handle keyboard input - returns true if app should quit
    pub fn handle_key(&mut self, key: KeyEvent) -> Result<bool> {
        // Command mode handling
        if self.mode == TrackerMode::Command {
            return self.handle_command_key(key);
        }

        // Normal mode handling
        // Note: Check note entry FIRST (cursor_col priority)
        match (self.cursor_col < 4, key.code) {
            // === NOTE ENTRY (M8-style, left hand home row) ===
            // Left hand home row (white keys): A S D F G
            (true, KeyCode::Char('a')) => self.enter_note(0),  // C
            (true, KeyCode::Char('s')) => self.enter_note(2),  // D
            (true, KeyCode::Char('d')) => self.enter_note(4),  // E
            (true, KeyCode::Char('f')) => self.enter_note(5),  // F
            (true, KeyCode::Char('g')) => self.enter_note(7),  // G
            (true, KeyCode::Char('z')) => self.enter_note(9),  // A
            (true, KeyCode::Char('x')) => self.enter_note(11), // B
            (true, KeyCode::Char('c')) => self.enter_note(12), // C (octave)
            (true, KeyCode::Char('v')) => self.enter_note(14), // D (octave)

            // Sharps (row above): W E / T Y
            (true, KeyCode::Char('w')) => self.enter_note(1),  // C#
            (true, KeyCode::Char('e')) => self.enter_note(3),  // D#
            (true, KeyCode::Char('r')) => self.enter_note(6),  // F#
            (true, KeyCode::Char('t')) => self.enter_note(8),  // G#
            (true, KeyCode::Char('y')) => self.enter_note(10), // A#

            // === COMMANDS (all columns) ===
            _ => {}
        }

        // Now handle other commands (note keys won't conflict)
        match key.code {
            // Enter command mode
            KeyCode::Char(':') if !matches!(key.modifiers, KeyModifiers::SHIFT) => {
                self.mode = TrackerMode::Command;
                self.command_buffer.clear();
                self.status_message.clear();
            }

            // ESC - collapse selection AND exit adjust mode (Helix standard)
            KeyCode::Esc => {
                self.selection_start_row = self.cursor_row;
                self.selection_end_row = self.cursor_row;
                self.selection_start_col = self.cursor_col;
                self.selection_end_col = self.cursor_col;
                self.mode = TrackerMode::Normal;
            }

            // Enter adjust mode (like Helix insert)
            KeyCode::Char('i') if self.mode != TrackerMode::Adjust => {
                self.mode = TrackerMode::Adjust;
                self.status_message = "ADJUST: j/k=±1 h/l=±10 (no navigation) ESC=exit".to_string();
                self.status_type = StatusType::Info;
            }

            // Ctrl+C always quits
            KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                return Ok(true);
            }

            // Select mode toggle (Helix 'V' - shift to avoid note conflict)
            KeyCode::Char('V') if key.modifiers.contains(KeyModifiers::SHIFT) => {
                self.mode = if self.mode == TrackerMode::Select {
                    TrackerMode::Normal
                } else {
                    TrackerMode::Select
                };
            }

            // Select row (Helix 'x') - works when NOT in note columns to avoid conflict
            KeyCode::Char('x') if self.cursor_col >= 4 && self.mode != TrackerMode::Adjust => {
                self.selection_start_row = self.cursor_row;
                self.selection_end_row = self.cursor_row;
                self.selection_start_col = 0;
                self.selection_end_col = 6;
            }
            // Shift+X works anywhere
            KeyCode::Char('X') if key.modifiers.contains(KeyModifiers::SHIFT) => {
                self.selection_start_row = self.cursor_row;
                self.selection_end_row = self.cursor_row;
                self.selection_start_col = 0;
                self.selection_end_col = 6;
            }

            // Note: ';' is also used for octave down when in non-note columns
            // Collapse selection only works in note columns to avoid conflict

            // Navigation (ONLY in Normal/Select - not in Adjust)
            KeyCode::Char('h') if self.mode != TrackerMode::Adjust => {
                self.move_cursor_left();
            }
            KeyCode::Char('l') if self.mode != TrackerMode::Adjust => {
                self.move_cursor_right();
            }
            KeyCode::Char('j') if self.mode != TrackerMode::Adjust => {
                self.move_cursor_down();
            }
            KeyCode::Char('k') if self.mode != TrackerMode::Adjust => {
                self.move_cursor_up();
            }

            // Adjustment (ONLY in Adjust mode - no navigation!)
            KeyCode::Char('j') if self.mode == TrackerMode::Adjust => {
                self.adjust_value_fine(-1);   // j = down by 1
            }
            KeyCode::Char('k') if self.mode == TrackerMode::Adjust => {
                self.adjust_value_fine(1);    // k = up by 1
            }
            KeyCode::Char('h') if self.mode == TrackerMode::Adjust => {
                self.adjust_value_fine(-10);  // h = down by 10
            }
            KeyCode::Char('l') if self.mode == TrackerMode::Adjust => {
                self.adjust_value_fine(10);   // l = up by 10
            }

            // Space: Toggle adjust mode, or insert note
            KeyCode::Char(' ') if self.cursor_col < 4 => {
                if self.mode == TrackerMode::Adjust {
                    // Exit adjust mode
                    self.mode = TrackerMode::Normal;
                    self.status_message.clear();
                } else {
                    let pattern = self.pattern.read();
                    let current_note = pattern.steps[self.cursor_row].notes[self.cursor_col];

                    if current_note == 0 {
                        // Empty cell: insert C
                        drop(pattern);
                        self.enter_note(0);
                    } else {
                        // Note exists: enter adjust mode
                        drop(pattern);
                        self.mode = TrackerMode::Adjust;
                        self.status_message = "ADJUST: j/k=±1 h/l=±10 Space/ESC=exit".to_string();
                        self.status_type = StatusType::Info;
                    }
                }
            }
            // Space in other columns: toggle playback
            KeyCode::Char(' ') => {
                self.transport.toggle();
            }

            // Yank (copy) - always works, no conflicts with 'y'
            KeyCode::Char('y') if self.mode != TrackerMode::Adjust => {
                self.yank_selection();
            }

            // Delete (cut) - Helix 'd' works when NOT in note columns
            KeyCode::Char('d') if self.cursor_col >= 4 && self.mode != TrackerMode::Adjust => {
                self.delete_selection();
            }
            // Shift+D works anywhere
            KeyCode::Char('D') if key.modifiers.contains(KeyModifiers::SHIFT) => {
                self.delete_selection();
            }
            // Delete/Backspace keys work anywhere
            KeyCode::Delete | KeyCode::Backspace => {
                self.delete_selection();
            }

            // Paste - avoid 'p' conflict: use Shift+P OR just in note columns
            KeyCode::Char('p') if self.cursor_col < 4 && self.mode != TrackerMode::Adjust => {
                if let Some(_) = self.clipboard {
                    self.paste_clipboard(false);
                }
            }
            KeyCode::Char('P') if key.modifiers.contains(KeyModifiers::SHIFT) => {
                if let Some(_) = self.clipboard {
                    self.paste_clipboard(false);
                }
            }

            // Clear (only when NOT in note column to avoid conflict with 'c'=E)
            KeyCode::Char('C') if key.modifiers.contains(KeyModifiers::SHIFT) => {
                self.clear_selection();
            }

            // Adjust (context-aware: cell value in matrix, effect parameter elsewhere)
            KeyCode::Char('=') => {
                if self.cursor_col < 4 {
                    // In note columns: adjust note
                    self.adjust_value(1);
                } else {
                    // In other columns: adjust selected effect
                    self.adjust_effect(10);
                }
            }
            KeyCode::Char('-') => {
                if self.cursor_col < 4 {
                    // In note columns: adjust note
                    self.adjust_value(-1);
                } else {
                    // In other columns: adjust selected effect
                    self.adjust_effect(-10);
                }
            }
            KeyCode::Char('+') => {
                self.adjust_value(1);
            }
            KeyCode::Char('_') => {
                self.adjust_value(-1);
            }

            // Octave (right hand bottom - , and . when NOT entering notes)
            KeyCode::Char(',') if self.cursor_col >= 4 => {
                self.current_octave = self.current_octave.saturating_sub(1).max(1);
                self.status_message = format!("Octave: {}", self.current_octave);
                self.status_type = StatusType::Info;
            }
            KeyCode::Char('.') if self.cursor_col >= 4 => {
                self.current_octave = self.current_octave.saturating_add(1).min(7);
                self.status_message = format!("Octave: {}", self.current_octave);
                self.status_type = StatusType::Info;
            }

            // Tempo
            KeyCode::Char('t') => {
                let mut pattern = self.pattern.write();
                pattern.tempo = pattern.tempo.saturating_sub(10).max(30);
                self.transport.set_tempo(pattern.tempo);
            }
            KeyCode::Char('T') => {
                let mut pattern = self.pattern.write();
                pattern.tempo = pattern.tempo.saturating_add(10).min(240);
                self.transport.set_tempo(pattern.tempo);
            }

            // Select which CC to control (right hand top row - easy!)
            KeyCode::Char('u') => {
                self.selected_cc = 1;
                self.status_message = format!("Selected: Density (current: {})", self.cc_density);
                self.status_type = StatusType::Info;
            }
            KeyCode::Char('i') => {
                self.selected_cc = 2;
                self.status_message = format!("Selected: Grain Size (current: {})", self.cc_size);
                self.status_type = StatusType::Info;
            }
            KeyCode::Char('o') => {
                self.selected_cc = 3;
                self.status_message = format!("Selected: Mix (current: {})", self.cc_mix);
                self.status_type = StatusType::Info;
            }
            KeyCode::Char('p') if !key.modifiers.contains(KeyModifiers::SHIFT) => {
                self.selected_cc = 4;
                self.status_message = format!("Selected: Feedback (current: {})", self.cc_feedback);
                self.status_type = StatusType::Info;
            }

            // Adjust selected effect (right hand - super easy!)
            KeyCode::Char('-') if self.cursor_col >= 4 => {
                self.adjust_effect(-10);
            }
            KeyCode::Char('=') => {
                self.adjust_effect(10);
            }
            KeyCode::Char('f') => {
                self.freeze = !self.freeze;
                let _ = self.midi_tx.send(MidiMessage::ControlChange {
                    controller: 64,
                    value: if self.freeze { 127 } else { 0 },
                });
                self.status_message = format!("Freeze: {}", if self.freeze { "ON" } else { "OFF" });
                self.status_type = StatusType::Success;
            }
            KeyCode::Tab => {
                // Cycle through modes
                self.effect_mode = match self.effect_mode {
                    0 => 32,
                    32 => 64,
                    64 => 96,
                    _ => 0,
                };
                let mode_name = match self.effect_mode {
                    0 => "Granular",
                    32 => "Shimmer",
                    64 => "Glitch",
                    _ => "Clouds",
                };
                let _ = self.midi_tx.send(MidiMessage::ControlChange {
                    controller: 70,
                    value: self.effect_mode,
                });
                self.status_message = format!("Mode: {}", mode_name);
                self.status_type = StatusType::Success;
            }

            _ => {}
        }

        Ok(false)
    }

    fn handle_command_key(&mut self, key: KeyEvent) -> Result<bool> {
        match key.code {
            KeyCode::Enter => {
                let should_quit = self.execute_command()?;
                self.mode = TrackerMode::Normal;
                self.command_buffer.clear();
                return Ok(should_quit);
            }
            KeyCode::Esc => {
                self.mode = TrackerMode::Normal;
                self.command_buffer.clear();
                self.status_message.clear();
            }
            KeyCode::Backspace => {
                self.command_buffer.pop();
            }
            KeyCode::Char(c) => {
                self.command_buffer.push(c);
            }
            _ => {}
        }
        Ok(false)
    }

    fn execute_command(&mut self) -> Result<bool> {
        let cmd = self.command_buffer.trim().to_string();

        match cmd.as_str() {
            "q" | "quit" => {
                if self.modified {
                    self.status_message = "Unsaved changes! Use :q! or :wq".to_string();
                    self.status_type = StatusType::Error;
                    Ok(false)
                } else {
                    // Send all notes off before quitting
                    let _ = self.midi_tx.send(MidiMessage::ControlChange {
                        controller: 123,
                        value: 0,
                    });
                    Ok(true)
                }
            }
            "q!" | "quit!" => {
                // Send all notes off
                let _ = self.midi_tx.send(MidiMessage::ControlChange {
                    controller: 123,
                    value: 0,
                });
                Ok(true)
            }
            "w" | "write" => {
                self.save_pattern(None)?;
                Ok(false)
            }
            "wq" => {
                self.save_pattern(None)?;
                Ok(true)
            }
            cmd if cmd.starts_with("w ") => {
                let filename = cmd.strip_prefix("w ").unwrap();
                self.save_pattern(Some(filename.to_string()))?;
                Ok(false)
            }
            cmd if cmd.starts_with("e ") => {
                let filename = cmd.strip_prefix("e ").unwrap();
                self.load_pattern(filename)?;
                Ok(false)
            }
            _ => {
                self.status_message = format!("Unknown command: {}", cmd);
                self.status_type = StatusType::Error;
                Ok(false)
            }
        }
    }

    fn save_pattern(&mut self, filename: Option<String>) -> Result<()> {
        let pattern = self.pattern.read();
        let name = filename.unwrap_or_else(|| pattern.name.clone());
        let filepath = if name.ends_with(".toml") {
            name.clone()
        } else {
            format!("{}.toml", name)
        };

        let toml_str = toml::to_string_pretty(&*pattern)?;
        std::fs::write(&filepath, toml_str)?;

        self.modified = false;
        self.status_message = format!("Saved to {}", filepath);
        self.status_type = StatusType::Success;

        Ok(())
    }

    fn load_pattern(&mut self, filename: &str) -> Result<()> {
        let filepath = if filename.ends_with(".toml") {
            filename.to_string()
        } else {
            format!("{}.toml", filename)
        };

        let toml_str = std::fs::read_to_string(&filepath)?;
        let loaded: Pattern = toml::from_str(&toml_str)?;

        let mut pattern = self.pattern.write();
        *pattern = loaded;

        self.modified = false;
        self.status_message = format!("Loaded {}", filepath);
        self.status_type = StatusType::Success;

        Ok(())
    }

    fn move_cursor_left(&mut self) {
        if self.mode == TrackerMode::Select {
            self.cursor_col = self.cursor_col.saturating_sub(1);
            self.selection_start_col = self.cursor_col;
        } else {
            self.cursor_col = self.cursor_col.saturating_sub(1);
            // Selection follows cursor
            self.selection_start_col = self.cursor_col;
            self.selection_end_col = self.cursor_col;
            self.selection_start_row = self.cursor_row;
            self.selection_end_row = self.cursor_row;
        }
    }

    fn move_cursor_right(&mut self) {
        if self.mode == TrackerMode::Select {
            self.cursor_col = (self.cursor_col + 1).min(6);
            self.selection_end_col = self.cursor_col;
        } else {
            self.cursor_col = (self.cursor_col + 1).min(6);
            // Selection follows cursor
            self.selection_start_col = self.cursor_col;
            self.selection_end_col = self.cursor_col;
            self.selection_start_row = self.cursor_row;
            self.selection_end_row = self.cursor_row;
        }
    }

    fn move_cursor_down(&mut self) {
        let pattern_len = self.pattern.read().len();
        if self.mode == TrackerMode::Select {
            self.cursor_row = (self.cursor_row + 1).min(pattern_len - 1);
            self.selection_end_row = self.cursor_row;
        } else {
            self.cursor_row = (self.cursor_row + 1).min(pattern_len - 1);
            // Selection follows cursor
            self.selection_start_row = self.cursor_row;
            self.selection_end_row = self.cursor_row;
            self.selection_start_col = self.cursor_col;
            self.selection_end_col = self.cursor_col;
        }
    }

    fn move_cursor_up(&mut self) {
        if self.mode == TrackerMode::Select {
            self.cursor_row = self.cursor_row.saturating_sub(1);
            self.selection_start_row = self.cursor_row;
        } else {
            self.cursor_row = self.cursor_row.saturating_sub(1);
            // Selection follows cursor
            self.selection_start_row = self.cursor_row;
            self.selection_end_row = self.cursor_row;
            self.selection_start_col = self.cursor_col;
            self.selection_end_col = self.cursor_col;
        }
    }

    fn enter_note(&mut self, scale_degree: u8) {
        let scale = [0, 2, 4, 5, 7, 9, 11, 12, 14, 16]; // C major
        if (scale_degree as usize) < scale.len() {
            let note = (self.current_octave * 12) + scale[scale_degree as usize];

            let mut pattern = self.pattern.write();
            pattern.steps[self.cursor_row].notes[self.cursor_col] = note;

            self.modified = true;
            self.status_message.clear();

            // Auto-advance to next row (tracker behavior)
            drop(pattern);
            self.cursor_row = (self.cursor_row + 1).min(self.pattern.read().len() - 1);
        }
    }

    fn adjust_effect(&mut self, delta: i32) {
        let (controller, current_value, param_name) = match self.selected_cc {
            1 => (1, &mut self.cc_density, "Density"),
            2 => (2, &mut self.cc_size, "Grain Size"),
            3 => (3, &mut self.cc_mix, "Mix"),
            4 => (4, &mut self.cc_feedback, "Feedback"),
            _ => return,
        };

        let new_value = (*current_value as i32 + delta).clamp(0, 127) as u8;
        *current_value = new_value;

        let _ = self.midi_tx.send(MidiMessage::ControlChange {
            controller,
            value: new_value,
        });

        self.status_message = format!("{}: {}", param_name, new_value);
        self.status_type = StatusType::Info;
    }

    fn adjust_value_fine(&mut self, delta: i32) {
        let mut pattern = self.pattern.write();
        let step = &mut pattern.steps[self.cursor_row];

        match self.cursor_col {
            0..=3 => {
                // Adjust note by semitone
                let current = step.notes[self.cursor_col];
                if current > 0 {
                    step.notes[self.cursor_col] = ((current as i32 + delta).clamp(1, 127)) as u8;
                    self.modified = true;
                }
            }
            4 => {
                // Adjust velocity by 1
                step.velocity = ((step.velocity as i32 + delta).clamp(10, 127)) as u8;
                self.modified = true;
            }
            5 => {
                // Cycle duration
                if delta > 0 {
                    step.duration = step.duration.next();
                } else if delta < 0 {
                    // Cycle backwards
                    step.duration = match step.duration {
                        NoteDuration::Eighth => NoteDuration::Whole,
                        NoteDuration::Quarter => NoteDuration::Eighth,
                        NoteDuration::Half => NoteDuration::Quarter,
                        NoteDuration::Whole => NoteDuration::Half,
                    };
                }
                self.modified = true;
            }
            6 => {
                // Adjust FX by 1
                step.fx_param = ((step.fx_param as i32 + delta).clamp(0, 127)) as u8;
                self.modified = true;
            }
            _ => {}
        }
    }

    fn adjust_value(&mut self, delta: i32) {
        // Coarse adjustment (for ±/= keys)
        let mut pattern = self.pattern.write();
        let step = &mut pattern.steps[self.cursor_row];

        match self.cursor_col {
            0..=3 => {
                // Adjust note by semitone
                let current = step.notes[self.cursor_col];
                if current > 0 {
                    step.notes[self.cursor_col] = ((current as i32 + delta).clamp(1, 127)) as u8;
                    self.modified = true;
                }
            }
            4 => {
                // Adjust velocity by 10
                step.velocity = ((step.velocity as i32 + delta * 10).clamp(10, 127)) as u8;
                self.modified = true;
            }
            5 => {
                // Cycle duration
                if delta > 0 {
                    step.duration = step.duration.next();
                }
                self.modified = true;
            }
            6 => {
                // Adjust FX by 10
                step.fx_param = ((step.fx_param as i32 + delta * 10).clamp(0, 127)) as u8;
                self.modified = true;
            }
            _ => {}
        }
    }

    fn yank_selection(&mut self) {
        let row_start = self.selection_start_row.min(self.selection_end_row);
        let row_end = self.selection_start_row.max(self.selection_end_row);
        let col_start = self.selection_start_col.min(self.selection_end_col);
        let col_end = self.selection_start_col.max(self.selection_end_col);

        let pattern = self.pattern.read();
        let mut copied = Vec::new();

        for row in row_start..=row_end {
            if row < pattern.steps.len() {
                let mut row_data = Vec::new();
                for col in col_start..=col_end {
                    let cell = self.get_cell_value(&pattern.steps[row], col);
                    row_data.push(cell);
                }
                copied.push(row_data);
            }
        }

        self.clipboard = Some(copied);
    }

    fn delete_selection(&mut self) {
        self.yank_selection();
        self.clear_selection();
    }

    fn clear_selection(&mut self) {
        let row_start = self.selection_start_row.min(self.selection_end_row);
        let row_end = self.selection_start_row.max(self.selection_end_row);
        let col_start = self.selection_start_col.min(self.selection_end_col);
        let col_end = self.selection_start_col.max(self.selection_end_col);

        let mut pattern = self.pattern.write();

        for row in row_start..=row_end {
            if row < pattern.steps.len() {
                for col in col_start..=col_end {
                    self.clear_cell(&mut pattern.steps[row], col);
                }
            }
        }

        self.modified = true;
        self.status_message.clear();
    }

    fn paste_clipboard(&mut self, before: bool) {
        if let Some(ref clipboard) = self.clipboard {
            let paste_row = if before {
                self.cursor_row
            } else {
                self.cursor_row
            };
            let paste_col = self.cursor_col;

            let mut pattern = self.pattern.write();

            for (r_offset, row_data) in clipboard.iter().enumerate() {
                let target_row = paste_row + r_offset;
                if target_row < pattern.steps.len() {
                    for (c_offset, value) in row_data.iter().enumerate() {
                        let target_col = paste_col + c_offset;
                        if target_col < 7 {
                            self.set_cell_value(&mut pattern.steps[target_row], target_col, *value);
                        }
                    }
                }
            }

            self.modified = true;
            self.status_message.clear();
        }
    }

    fn get_cell_value(&self, step: &Step, col: usize) -> CellValue {
        match col {
            0..=3 => CellValue::Note(step.notes[col]),
            4 => CellValue::Velocity(step.velocity),
            5 => CellValue::Duration(step.duration),
            6 => CellValue::FxParam(step.fx_param),
            _ => CellValue::Note(0),
        }
    }

    fn set_cell_value(&self, step: &mut Step, col: usize, value: CellValue) {
        match (col, value) {
            (0..=3, CellValue::Note(n)) => step.notes[col] = n,
            (4, CellValue::Velocity(v)) => step.velocity = v,
            (5, CellValue::Duration(d)) => step.duration = d,
            (6, CellValue::FxParam(f)) => step.fx_param = f,
            _ => {}
        }
    }

    fn clear_cell(&self, step: &mut Step, col: usize) {
        match col {
            0..=3 => step.notes[col] = 0,
            4 => step.velocity = 100,
            5 => step.duration = NoteDuration::Quarter,
            6 => step.fx_param = 0,
            _ => {}
        }
    }
}
