use std::sync::Arc;
use parking_lot::RwLock;
use crossbeam::channel::Sender;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{
    backend::Backend,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Cell, Paragraph, Row, Gauge, Table},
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
        // Main vertical layout: header, main area, footer
        let vertical_chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(6),  // Header (with progress bar)
                Constraint::Min(0),     // Main area (with panels)
                Constraint::Length(10), // Footer/help
            ])
            .split(f.area());

        // Horizontal layout for main area: left panel, matrix, right panel
        let horizontal_chunks = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([
                Constraint::Length(20), // Left info panel
                Constraint::Min(0),     // Matrix (center)
                Constraint::Length(25), // Right help panel
            ])
            .split(vertical_chunks[1]);

        self.render_header(f, vertical_chunks[0]);
        self.render_info_panel(f, horizontal_chunks[0]);
        self.render_matrix(f, horizontal_chunks[1]);
        self.render_help_panel(f, horizontal_chunks[2]);
        self.render_footer(f, vertical_chunks[2]);
    }

    fn render_header(&self, f: &mut Frame, area: Rect) {
        let pattern = self.pattern.read();
        let transport_state = self.transport.get_state();

        // Create outer block with title
        let outer_block = Block::default()
            .borders(Borders::ALL)
            .title(Span::styled(
                " Daisy Tracker ",
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD)
            ))
            .style(Style::default().bg(Color::Black));

        let inner_area = outer_block.inner(area);
        f.render_widget(outer_block, area);

        // Split inner area into 3 rows: info line 1, info line 2, progress bar
        let rows = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(1),  // First info line
                Constraint::Length(1),  // Second info line
                Constraint::Min(1),     // Progress bar
            ])
            .split(inner_area);

        // === First Line: Pattern name, modified indicator, tempo, effect mode ===
        let modified_indicator = if self.modified { " [+]" } else { "" };

        let effect_mode_name = match self.effect_mode {
            0 => "Granular",
            32 => "Shimmer",
            64 => "Glitch",
            _ => "Clouds",
        };

        let freeze_indicator = if self.freeze { " 🔒" } else { "" };

        let first_line = Line::from(vec![
            Span::styled(" ♪ ", Style::default().fg(Color::Magenta)),
            Span::styled(
                format!("{}.toml", pattern.name),
                Style::default()
                    .fg(Color::White)
                    .add_modifier(Modifier::BOLD)
            ),
            Span::styled(
                modified_indicator,
                Style::default().fg(Color::Yellow)
            ),
            Span::raw("          "),
            Span::styled(
                format!("{} BPM", pattern.tempo),
                Style::default().fg(Color::Cyan)
            ),
            Span::raw("          "),
            Span::styled("FX: ", Style::default().fg(Color::DarkGray)),
            Span::styled(
                effect_mode_name,
                Style::default().fg(Color::Magenta).add_modifier(Modifier::BOLD)
            ),
            Span::styled(
                freeze_indicator,
                Style::default().fg(Color::Yellow)
            ),
        ]);

        let first_paragraph = Paragraph::new(first_line);
        f.render_widget(first_paragraph, rows[0]);

        // === Second Line: Playback status and effect parameters ===
        let (status_icon, status_text, status_color) = if transport_state.playing {
            ("▶", "PLAYING", Color::Green)
        } else {
            ("⏸", "STOPPED", Color::DarkGray)
        };

        let second_line = Line::from(vec![
            Span::styled(
                format!(" {} ", status_icon),
                Style::default()
                    .fg(status_color)
                    .add_modifier(Modifier::BOLD)
            ),
            Span::styled(
                status_text,
                Style::default()
                    .fg(status_color)
                    .add_modifier(Modifier::BOLD)
            ),
            Span::raw("  "),
            Span::styled(
                format!("D:{:3} S:{:3} M:{:3} F:{:3}",
                    self.cc_density,
                    self.cc_size,
                    self.cc_mix,
                    self.cc_feedback),
                Style::default().fg(Color::Yellow)
            ),
        ]);

        let second_paragraph = Paragraph::new(second_line);
        f.render_widget(second_paragraph, rows[1]);

        // === Third Line: Progress bar ===
        let current_step = transport_state.current_step + 1;
        let total_steps = pattern.len();
        let progress_ratio = current_step as f64 / total_steps as f64;

        let gauge_color = if transport_state.playing {
            Color::Green
        } else {
            Color::DarkGray
        };

        let gauge = Gauge::default()
            .gauge_style(Style::default().fg(gauge_color).bg(Color::Black))
            .ratio(progress_ratio)
            .label(format!(" {:02}/{:02} ", current_step, total_steps));

        f.render_widget(gauge, rows[2]);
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

    fn render_info_panel(&self, f: &mut Frame, area: Rect) {
        let pattern = self.pattern.read();
        let transport_state = self.transport.get_state();

        let status_symbol = if transport_state.playing {
            "▶"
        } else {
            "⏸"
        };

        let clipboard_info = if let Some(ref clip) = self.clipboard {
            format!("{}x{}", clip[0].len(), clip.len())
        } else {
            "None".to_string()
        };

        let mode_str = match self.mode {
            TrackerMode::Normal => "Normal",
            TrackerMode::Select => "Select",
            TrackerMode::Adjust => "Adjust",
            TrackerMode::Command => "Command",
        };

        let lines = vec![
            Line::from(vec![
                Span::styled("Status: ", Style::default().fg(Color::DarkGray)),
                Span::styled(format!("{} ", status_symbol), Style::default().fg(Color::Cyan)),
                Span::styled(
                    if transport_state.playing { "Playing" } else { "Stopped" },
                    Style::default().fg(if transport_state.playing { Color::Green } else { Color::Gray })
                ),
            ]),
            Line::from(""),
            Line::from(vec![
                Span::styled("Pattern: ", Style::default().fg(Color::DarkGray)),
                Span::styled(&pattern.name, Style::default().fg(Color::White)),
            ]),
            Line::from(vec![
                Span::styled("Tempo: ", Style::default().fg(Color::DarkGray)),
                Span::styled(format!("{} BPM", pattern.tempo), Style::default().fg(Color::White)),
            ]),
            Line::from(vec![
                Span::styled("Steps: ", Style::default().fg(Color::DarkGray)),
                Span::styled(format!("{}", pattern.len()), Style::default().fg(Color::White)),
            ]),
            Line::from(""),
            Line::from(vec![
                Span::styled("Octave: ", Style::default().fg(Color::DarkGray)),
                Span::styled(format!("{}", self.current_octave), Style::default().fg(Color::White)),
            ]),
            Line::from(vec![
                Span::styled("Clipboard: ", Style::default().fg(Color::DarkGray)),
                Span::styled(clipboard_info, Style::default().fg(Color::White)),
            ]),
            Line::from(""),
            Line::from(vec![
                Span::styled("Mode: ", Style::default().fg(Color::DarkGray)),
                Span::styled(mode_str, Style::default().fg(Color::Yellow)),
            ]),
        ];

        let info_panel = Paragraph::new(lines)
            .block(Block::default().borders(Borders::ALL).title("Info"));

        f.render_widget(info_panel, area);
    }

    fn render_help_panel(&self, f: &mut Frame, area: Rect) {
        let help_lines = match self.mode {
            TrackerMode::Normal => vec![
                Line::from(Span::styled("Navigation", Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD))),
                Line::from("h/j/k/l: Move cursor"),
                Line::from(""),
                Line::from(Span::styled("Modes", Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD))),
                Line::from("i: Enter Adjust mode"),
                Line::from("Space: Adjust + add"),
                Line::from("       note if empty"),
                Line::from("v: Select mode"),
                Line::from("Enter: Play/pause"),
                Line::from(""),
                Line::from(Span::styled("Edit", Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD))),
                Line::from("+/-: Adjust value"),
                Line::from("y: Yank (copy)"),
                Line::from("d: Delete (cut)"),
                Line::from("p: Paste"),
                Line::from("c: Clear"),
                Line::from(""),
                Line::from(Span::styled("Other", Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD))),
                Line::from("t/T: Tempo ±10"),
                Line::from("Q/W: Octave dn/up"),
                Line::from(":w: Save"),
                Line::from(":q: Quit"),
            ],
            TrackerMode::Adjust => vec![
                Line::from(Span::styled("Adjust Mode", Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD))),
                Line::from(""),
                Line::from(Span::styled("Value Adjust:", Style::default().fg(Color::Cyan))),
                Line::from("j/k: ±1"),
                Line::from("h/l: ±10"),
                Line::from(""),
                Line::from(Span::styled("Note Entry:", Style::default().fg(Color::Cyan))),
                Line::from("asdfg: C D E F G"),
                Line::from("zxcv: A B C D"),
                Line::from("werty: C# D# F# G# A#"),
                Line::from(""),
                Line::from("Enter: Play/pause"),
                Line::from("Space/ESC: Exit"),
                Line::from(""),
                Line::from(Span::styled("Note:", Style::default().fg(Color::DarkGray))),
                Line::from("Navigation disabled"),
            ],
            TrackerMode::Select => vec![
                Line::from(Span::styled("Select Mode", Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD))),
                Line::from(""),
                Line::from("h/j/k/l: Expand"),
                Line::from("           selection"),
                Line::from(""),
                Line::from("y: Yank (copy)"),
                Line::from("d: Delete (cut)"),
                Line::from("p: Paste"),
                Line::from("c: Clear"),
                Line::from("x: Select/expand row"),
                Line::from("X: Expand row up"),
                Line::from(""),
                Line::from("v: Exit select"),
                Line::from("ESC: Cancel"),
            ],
            TrackerMode::Command => vec![
                Line::from(Span::styled("Command Mode", Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD))),
                Line::from(""),
                Line::from(":w - Save pattern"),
                Line::from(":wq - Save & quit"),
                Line::from(":q - Quit"),
                Line::from(":q! - Force quit"),
                Line::from(""),
                Line::from(":w <name> - Save as"),
                Line::from(":e <name> - Load"),
                Line::from(""),
                Line::from("ESC: Cancel"),
            ],
        };

        let help_panel = Paragraph::new(help_lines)
            .block(Block::default().borders(Borders::ALL).title("Quick Help"));

        f.render_widget(help_panel, area);
    }

    fn render_footer(&self, f: &mut Frame, area: Rect) {
        // Split footer into 3 sections: status message, quick stats, mode help
        let footer_chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(3),  // Status message area
                Constraint::Length(3),  // Quick stats
                Constraint::Length(4),  // Mode help
            ])
            .split(area);

        // === 1. STATUS MESSAGE AREA ===
        if self.mode == TrackerMode::Command {
            // Command mode shows command buffer
            let command_text = format!(":{}_", self.command_buffer);
            let command_widget = Paragraph::new(command_text)
                .style(Style::default().fg(Color::White).add_modifier(Modifier::BOLD))
                .block(Block::default().borders(Borders::ALL).style(Style::default().fg(Color::Magenta)));
            f.render_widget(command_widget, footer_chunks[0]);
        } else if !self.status_message.is_empty() {
            // Show status message with icon and color
            let (prefix, color) = match self.status_type {
                StatusType::Success => ("✓", Color::Green),
                StatusType::Error => ("✗", Color::Red),
                StatusType::Info => ("ℹ", Color::Cyan),
            };
            let status_text = format!(" {} {}", prefix, self.status_message);
            let status_widget = Paragraph::new(status_text)
                .style(Style::default().fg(color).add_modifier(Modifier::BOLD))
                .block(Block::default().borders(Borders::ALL).style(Style::default().fg(color)));
            f.render_widget(status_widget, footer_chunks[0]);
        } else {
            // Empty status area
            let empty_widget = Paragraph::new("")
                .block(Block::default().borders(Borders::ALL).style(Style::default().fg(Color::DarkGray)));
            f.render_widget(empty_widget, footer_chunks[0]);
        }

        // === 2. QUICK STATS ===
        let col_name = match self.cursor_col {
            0 => "Note1",
            1 => "Note2",
            2 => "Note3",
            3 => "Note4",
            4 => "Vel",
            5 => "Dur",
            6 => "FX",
            _ => "?",
        };

        let clipboard_info = if let Some(ref clip) = self.clipboard {
            format!(" │ Clip: {}×{}", clip[0].len(), clip.len())
        } else {
            String::new()
        };

        let mode_name = match self.effect_mode {
            0 => "Granular",
            32 => "Shimmer",
            64 => "Glitch",
            _ => "Clouds",
        };

        let freeze_str = if self.freeze { "Freeze" } else { "" };
        let freeze_display = if self.freeze { format!(" │ {}", freeze_str) } else { String::new() };

        let stats_text = format!(
            " Col: {} │ Oct: {} │ Mode: {}{}{}",
            col_name,
            self.current_octave,
            mode_name,
            freeze_display,
            clipboard_info
        );

        let stats_widget = Paragraph::new(stats_text)
            .style(Style::default().fg(Color::Cyan))
            .block(Block::default().borders(Borders::ALL).title("Stats"));

        f.render_widget(stats_widget, footer_chunks[1]);

        // === 3. MODE HELP ===
        let (mode_label, mode_color, help_text) = match self.mode {
            TrackerMode::Normal => (
                "NORMAL",
                Color::Blue,
                " hjkl=Nav │ i/Space=Adjust │ Enter=Play │ v=Select │ x/X=Row │ y=Yank │ d=Del │ p=Paste
 c=Clear │ +/-=±Val │ t/T=Tempo │ Q/W=Oct │ uiop=FX │ f=Freeze │ Tab=Mode │ :w/:q"
            ),
            TrackerMode::Select => (
                "SELECT",
                Color::Cyan,
                " hjkl=Expand │ x/X=Row dn/up │ y=Yank │ d=Delete │ p=Paste │ c=Clear │ ESC=Cancel"
            ),
            TrackerMode::Adjust => (
                "ADJUST",
                Color::Yellow,
                " j/k=±1 │ h/l=±10 │ asdfgzxcv=Notes │ werty=♯ │ Enter=Play │ Space/ESC=Exit
 (Navigation disabled - use for value adjustment and note entry)"
            ),
            TrackerMode::Command => (
                "COMMAND",
                Color::Magenta,
                " :w=Save │ :q=Quit │ :wq=Save&Quit │ :e FILE=Load │ Enter=Execute │ ESC=Cancel"
            ),
        };

        let mode_help = format!(" {} {}", mode_label, help_text);
        let help_widget = Paragraph::new(mode_help)
            .style(Style::default().fg(Color::White))
            .block(Block::default()
                .borders(Borders::ALL)
                .title("Controls")
                .style(Style::default().fg(mode_color))
                .border_style(Style::default().fg(mode_color)));

        f.render_widget(help_widget, footer_chunks[2]);
    }

    /// Handle keyboard input - returns true if app should quit
    pub fn handle_key(&mut self, key: KeyEvent) -> Result<bool> {
        // Command mode handling
        if self.mode == TrackerMode::Command {
            return self.handle_command_key(key);
        }

        // HELIX MODEL: Normal mode is for navigation only!
        // Note entry ONLY in Adjust mode (enter with 'i')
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

            // Select mode toggle (Helix 'v')
            KeyCode::Char('v') if self.mode != TrackerMode::Adjust => {
                self.mode = if self.mode == TrackerMode::Select {
                    TrackerMode::Normal
                } else {
                    TrackerMode::Select
                };
            }

            // Select row (Helix 'x') - expands selection downward
            KeyCode::Char('x') if self.mode != TrackerMode::Adjust => {
                // Check if we already have a row selection
                if self.selection_start_col == 0 && self.selection_end_col == 6 {
                    // Expand selection downward
                    let pattern_len = self.pattern.read().len();
                    self.selection_end_row = (self.selection_end_row + 1).min(pattern_len - 1);
                    self.cursor_row = self.selection_end_row;
                } else {
                    // Start new row selection
                    self.selection_start_row = self.cursor_row;
                    self.selection_end_row = self.cursor_row;
                    self.selection_start_col = 0;
                    self.selection_end_col = 6;
                }
            }

            // Select row upward (Helix 'X') - expands selection upward
            KeyCode::Char('X') if key.modifiers.contains(KeyModifiers::SHIFT) && self.mode != TrackerMode::Adjust => {
                // Check if we already have a row selection
                if self.selection_start_col == 0 && self.selection_end_col == 6 {
                    // Expand selection upward
                    self.selection_start_row = self.selection_start_row.saturating_sub(1);
                    self.cursor_row = self.selection_start_row;
                } else {
                    // Start new row selection with row above
                    let above_row = self.cursor_row.saturating_sub(1);
                    self.selection_start_row = above_row;
                    self.selection_end_row = self.cursor_row;
                    self.selection_start_col = 0;
                    self.selection_end_col = 6;
                    self.cursor_row = above_row;
                }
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

            // === NOTE ENTRY in Adjust mode (M8-style, left hand home row) ===
            // Only works in note columns AND Adjust mode (Helix-style)
            KeyCode::Char('a') if self.mode == TrackerMode::Adjust && self.cursor_col < 4 => {
                self.enter_note(0);  // C
            }
            KeyCode::Char('s') if self.mode == TrackerMode::Adjust && self.cursor_col < 4 => {
                self.enter_note(2);  // D
            }
            KeyCode::Char('d') if self.mode == TrackerMode::Adjust && self.cursor_col < 4 => {
                self.enter_note(4);  // E
            }
            KeyCode::Char('f') if self.mode == TrackerMode::Adjust && self.cursor_col < 4 => {
                self.enter_note(5);  // F
            }
            KeyCode::Char('g') if self.mode == TrackerMode::Adjust && self.cursor_col < 4 => {
                self.enter_note(7);  // G
            }
            KeyCode::Char('z') if self.mode == TrackerMode::Adjust && self.cursor_col < 4 => {
                self.enter_note(9);  // A
            }
            KeyCode::Char('x') if self.mode == TrackerMode::Adjust && self.cursor_col < 4 => {
                self.enter_note(11); // B
            }
            KeyCode::Char('c') if self.mode == TrackerMode::Adjust && self.cursor_col < 4 => {
                self.enter_note(12); // C (octave)
            }
            KeyCode::Char('v') if self.mode == TrackerMode::Adjust && self.cursor_col < 4 => {
                self.enter_note(14); // D (octave)
            }
            // Sharps (row above)
            KeyCode::Char('w') if self.mode == TrackerMode::Adjust && self.cursor_col < 4 => {
                self.enter_note(1);  // C#
            }
            KeyCode::Char('e') if self.mode == TrackerMode::Adjust && self.cursor_col < 4 => {
                self.enter_note(3);  // D#
            }
            KeyCode::Char('r') if self.mode == TrackerMode::Adjust && self.cursor_col < 4 => {
                self.enter_note(6);  // F#
            }
            KeyCode::Char('t') if self.mode == TrackerMode::Adjust && self.cursor_col < 4 => {
                self.enter_note(8);  // G#
            }
            KeyCode::Char('y') if self.mode == TrackerMode::Adjust && self.cursor_col < 4 => {
                self.enter_note(10); // A#
            }

            // Space: Smart enter/adjust key
            KeyCode::Char(' ') => {
                if self.mode == TrackerMode::Adjust {
                    // Already in Adjust mode: exit to Normal
                    self.mode = TrackerMode::Normal;
                    self.status_message.clear();
                } else {
                    // Enter Adjust mode
                    self.mode = TrackerMode::Adjust;

                    // If in note column and no note exists, add default note (C at current octave)
                    if self.cursor_col < 4 {
                        let mut pattern = self.pattern.write();
                        if pattern.steps[self.cursor_row].notes[self.cursor_col] == 0 {
                            pattern.steps[self.cursor_row].notes[self.cursor_col] = self.current_octave * 12;
                            self.modified = true;
                        }
                    }

                    self.status_message = "ADJUST: j/k=±1 h/l=±10 ESC/Space=exit".to_string();
                    self.status_type = StatusType::Info;
                }
            }

            // Enter: Toggle playback
            KeyCode::Enter => {
                self.transport.toggle();
            }

            // Yank (copy)
            KeyCode::Char('y') if self.mode != TrackerMode::Adjust => {
                self.yank_selection();
            }

            // Delete (cut)
            KeyCode::Char('d') if self.mode != TrackerMode::Adjust => {
                self.delete_selection();
            }
            // Delete/Backspace keys work anywhere
            KeyCode::Delete | KeyCode::Backspace => {
                self.delete_selection();
            }

            // Paste
            KeyCode::Char('p') if self.mode != TrackerMode::Adjust => {
                if let Some(_) = self.clipboard {
                    self.paste_clipboard(false);
                }
            }

            // Clear
            KeyCode::Char('c') if self.mode != TrackerMode::Adjust => {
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
