//! Colour transforms for caller-owned RGB data.
//!
//! ```
//! use mucolor::{get, Cat, Transform};
//! let cpu = Transform::new(get("arri-wg4-logc4")?.space,
//!                          get("acescg")?.space, Cat::Cat02)?.prepare_f32()?;
//! let mut pixels = [[0.2, 0.3, 0.4]];
//! cpu.apply_in_place(&mut pixels);
//! # Ok::<(), mucolor::Error>(())
//! ```
#![forbid(unsafe_code)]

pub mod catalogue;
pub mod curves;
pub mod math;
mod transform;
#[cfg(feature = "vulkan")]
pub mod vulkan;

pub use catalogue::*;
pub use curves::*;
pub use math::*;
pub use transform::*;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    Invalid(&'static str),
    UnknownSpace(String),
    Unsupported { index: usize, name: String },
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Invalid(reason) => f.write_str(reason),
            Self::UnknownSpace(name) => write!(f, "unknown colour space {name:?}"),
            Self::Unsupported { index, name } => write!(f, "unsupported stage {index} ({name})"),
        }
    }
}
impl std::error::Error for Error {}
