//! Pictures as applications send them.

use std::path::PathBuf;

/// A picture an application shows with something of its own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Picture {
    /// An icon name, to look up in the icon theme.
    Icon(String),
    File(PathBuf),
    /// Straight RGBA, `width * height * 4` bytes.
    Pixels {
        width: u32,
        height: u32,
        rgba: Vec<u8>,
    },
    /// What an image file contains.
    Encoded(Vec<u8>),
}

impl Picture {
    /// It has only a shape, and takes the color of the text around it.
    pub fn is_symbolic(&self) -> bool {
        matches!(self, Self::Icon(name) if name.ends_with("-symbolic"))
    }
}
