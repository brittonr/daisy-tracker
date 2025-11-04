use serde::{Deserialize, Serialize};

/// Duration of a note
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum Duration {
    Eighth,   // 1/8 beat
    Quarter,  // 1/4 beat
    Half,     // 1/2 beat
    Whole,    // 1 beat
}

impl Duration {
    pub fn to_seconds(&self, tempo: u16) -> f64 {
        let beat_duration = 60.0 / tempo as f64;
        match self {
            Duration::Eighth => beat_duration / 2.0,
            Duration::Quarter => beat_duration,
            Duration::Half => beat_duration * 2.0,
            Duration::Whole => beat_duration * 4.0,
        }
    }

    pub fn next(&self) -> Self {
        match self {
            Duration::Eighth => Duration::Quarter,
            Duration::Quarter => Duration::Half,
            Duration::Half => Duration::Whole,
            Duration::Whole => Duration::Eighth,
        }
    }

    pub fn symbol(&self) -> char {
        match self {
            Duration::Eighth => '·',
            Duration::Quarter => '•',
            Duration::Half => '●',
            Duration::Whole => '◉',
        }
    }
}

impl Default for Duration {
    fn default() -> Self {
        Duration::Quarter
    }
}

/// A single step in the tracker pattern
/// Corresponds to one row in the matrix
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Step {
    pub notes: [u8; 4],      // Up to 4 notes (0 = empty)
    pub velocity: u8,         // MIDI velocity (0-127)
    pub duration: Duration,   // Note length
    pub fx_param: u8,         // Effect parameter (0 = none)
}

impl Step {
    pub fn new() -> Self {
        Self {
            notes: [0, 0, 0, 0],
            velocity: 100,
            duration: Duration::Quarter,
            fx_param: 0,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.notes.iter().all(|&n| n == 0)
    }

    pub fn active_notes(&self) -> impl Iterator<Item = u8> + '_ {
        self.notes.iter().copied().filter(|&n| n > 0)
    }
}

impl Default for Step {
    fn default() -> Self {
        Self::new()
    }
}

/// Complete tracker pattern
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Pattern {
    pub name: String,
    pub tempo: u16,
    pub steps: Vec<Step>,
}

impl Pattern {
    pub fn new(name: String, length: usize) -> Self {
        Self {
            name,
            tempo: 120,
            steps: vec![Step::new(); length],
        }
    }

    pub fn len(&self) -> usize {
        self.steps.len()
    }

    pub fn is_empty(&self) -> bool {
        self.steps.is_empty()
    }
}

impl Default for Pattern {
    fn default() -> Self {
        // Create I-IV-V-I progression like Python version
        let mut pattern = Self::new("untitled".to_string(), 16);

        // Step 0: C major (C-E-G)
        pattern.steps[0].notes = [60, 64, 67, 0];
        pattern.steps[0].velocity = 100;
        pattern.steps[0].duration = Duration::Half;

        // Step 2: F major (F-A-C)
        pattern.steps[2].notes = [65, 69, 72, 0];
        pattern.steps[2].velocity = 100;
        pattern.steps[2].duration = Duration::Half;

        // Step 4: G major (G-B-D)
        pattern.steps[4].notes = [67, 71, 74, 0];
        pattern.steps[4].velocity = 100;
        pattern.steps[4].duration = Duration::Half;

        // Step 6: C major + octave (C-E-G-C)
        pattern.steps[6].notes = [60, 64, 67, 72];
        pattern.steps[6].velocity = 100;
        pattern.steps[6].duration = Duration::Half;

        pattern
    }
}
