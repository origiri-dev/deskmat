//! The brightness of the monitors.

/// What the shell asks for. Levels go from 0 to 1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BrightnessCommand {
    /// Make every monitor this bright.
    Set(f32),
    /// Read how bright they are; their own buttons change it unnoticed.
    Read,
    /// Look for the monitors again.
    Find,
}
