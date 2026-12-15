pub mod kokoro;
pub mod say;

use crate::Result;

pub use kokoro::{select_engine, KokoroEngine};
pub use say::SayEngine;

/// A text-to-speech backend. `speak` blocks until all chunks are spoken.
pub trait Engine {
    fn speak(&self, chunks: &[String]) -> Result<()>;
    fn name(&self) -> &'static str;
}
