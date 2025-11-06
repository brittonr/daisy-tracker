# Daisy Tracker

> **WARNING: Experimental Project**
> This is an experimental tracker built primarily with AI assistance as I'm working on other things. Expect rough edges, bugs, and incomplete features. 

FastTracker/Impulse Tracker-style MIDI sequencer in Rust with Helix-inspired modal editing.

## Quick Start

```bash
# Enter development environment
nix develop

# Run the tracker
cargo run --release
```

## Features

- FastTracker-style matrix interface with rectangular cell-based selection
- Polyphonic sequencing (up to 4 notes per step)
- Helix keybindings (selection-first workflow, visual by default)
- Pattern save/load in TOML format (`:w`, `:q`, `:wq` commands)
- Live effect control (Density, Size, Mix, Feedback, Freeze, Mode)
- Written in Rust (ratatui + midir)

## Basic Keybindings

### Navigation
- `h/j/k/l` - Move cursor left/down/up/right
- `Shift+Q/W` - Octave down/up
- `ESC` - Collapse selection

### Note Entry (Left Hand)
- `a s d f g` = C D E F G
- `z x c v` = A B C(octave) D(octave)
- `w e r t y` = C# D# F# G# A#

### Editing
- `+/-` - Adjust value in current cell
- `Shift+Y` - Yank (copy)
- `Shift+D` - Delete
- `Shift+P` - Paste
- `Shift+C` - Clear

### Playback
- `Space` - Play/Stop
- `t/T` - Tempo down/up

### Commands
- `:w` - Save pattern
- `:q` - Quit
- `:wq` - Save and quit
