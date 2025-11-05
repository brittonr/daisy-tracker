# Daisy Tracker

FastTracker/Impulse Tracker-style MIDI sequencer in Rust with Helix-inspired modal editing.

Built for the [Daisy Microcosm](https://github.com/brittonr/daisy-embassy) granular synthesizer, but works with any MIDI device.

## Features

✨ **FastTracker-style matrix interface** with rectangular cell-based selection
🎹 **Polyphonic sequencing** - up to 4 notes per step
⌨️  **Helix keybindings** - selection-first workflow, visual by default
💾 **Pattern save/load** - TOML format with `:w`, `:q`, `:wq` commands
🎚️ **Live effect control** - Density, Size, Mix, Feedback, Freeze, Mode
🦀 **Written in Rust** - fast, safe, cross-platform (ratatui + midir)

## Quick Start

```bash
# Enter development environment
nix develop

# Run the tracker
cargo run --release
```

The tracker will auto-connect to any MIDI device with "Microcosm", "Synth", "Granular", or "Daisy" in the name.

## Keybindings (Helix-style)

### Navigation
- `h/j/k/l` - Move cursor left/down/up/right through matrix
- `q/w` - Octave down/up
- `ESC` - Collapse selection to cursor

### Selection (Visual by Default)
- `v` - Toggle select mode (movements extend selection)
- `x` - Select entire row (all columns)
- `;` - Collapse selection to single cell

### Editing (No Number Keys!)
- **Letter keys for notes** (in note columns):
  - `a s e r f g u i o` = C D E F G A B C(octave)
  - Arranged like piano keys for easy playing
- `+/-` - Adjust value in current cell (note±semitone, velocity±10, etc)
- `c` - Clear selection

### Copy/Paste
- `y` - Yank (copy) selection rectangle
- `d` - Delete selection (yanks to clipboard first)
- `p` - Paste clipboard at cursor

### Playback
- `Space` - Play/Stop sequencer
- `t/T` - Tempo down/up (±10 BPM)

### Effects (Microcosm Controls - No Numbers!)
- **Shift+D** - Select Density parameter
- **Shift+S** - Select Grain Size parameter
- **Shift+M** - Select Mix parameter (dry/wet)
- **Shift+B** - Select Feedback parameter
- `[/]` - Decrease/increase selected effect (±10)
- `f` - Toggle Freeze
- `z` - Cycle effect mode (Granular→Shimmer→Glitch→Clouds)

### Commands
- `:w` - Save pattern
- `:w <filename>` - Save as filename
- `:q` - Quit (warns if unsaved)
- `:q!` - Force quit
- `:wq` - Save and quit
- `:e <filename>` - Load pattern

## Matrix Columns

| Column | Description | Edit Keys |
|--------|-------------|-----------|
| Note1-4 | MIDI notes (0-127) | 0-9 for C scale, +/- for semitones |
| Vel | Velocity (10-127) | +/- for ±10 |
| Dur | Duration (1/8, 1/4, 1/2, 1) | +/- cycles through |
| FX | Effect param (0-127) | +/- for ±10 |

## Example Workflow

**Build a chord progression:**
```
a e g        → Enter C major (C-E-G) in Note1-3, auto-advances
k            → Back to row 0
l            → Move to Note2 column
j j          → Navigate down while in Note2 column
r            → Add F note to row 2
l            → Move to Note3
u            → Add A (now F major chord!)
```

**Copy and rearrange:**
```
x x x        → Select 3 rows (entire rows)
y            → Yank (copy)
j j j j      → Move down 4 rows
p            → Paste!
```

**Add effects:**
```
Space        → Start playing
Shift+M      → Select Mix parameter (→Mix[] appears)
] ] ] ]      → Increase mix (brings in granular effect)
z            → Cycle to Shimmer mode
f            → Freeze buffer
```

**Save your work:**
```
:w my_pattern
→ "✓ Saved to my_pattern.toml"
:q
```

## Pattern File Format

Patterns are saved as TOML:

```toml
name = "my_pattern"
tempo = 120

[[steps]]
notes = [60, 64, 67, 0]
velocity = 100
duration = "Half"
fx_param = 0
```

## Building

```bash
# Development
cargo build

# Optimized release
cargo build --release

# Run
cargo run --release
```

## Dependencies

- **ratatui** - TUI framework
- **crossterm** - Terminal backend
- **midir** - Cross-platform MIDI I/O
- **serde** + **toml** - Pattern serialization
- **parking_lot** - Better locks
- **crossbeam** - Lock-free channels

## Architecture

- **Main thread**: UI rendering (ratatui event loop)
- **Playback thread**: Step sequencing with precise timing
- **MIDI thread**: Non-blocking MIDI output (midir)

Communication via `Arc<RwLock<>>` for shared pattern and `crossbeam::channel` for MIDI messages.

## License

MIT

## Credits

Created for the Daisy Microcosm synthesizer. Part of the [daisy-embassy](https://github.com/brittonr/daisy-embassy) experimental fork.
