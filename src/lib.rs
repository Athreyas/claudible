pub mod archive;
pub mod bundle;
pub mod clean;
pub mod config;
pub mod deps;
pub mod doctor;
pub mod engine;
pub mod error;
pub mod fsutil;
pub mod heard;
pub mod helper;
pub mod hooks;
pub mod log;
pub mod login_item;
pub mod menubar;
pub mod migrate;
pub mod models;
pub mod mute;
pub mod notify;
pub mod paths;
pub mod prompt;
pub mod setup;
pub mod shortcuts;
pub mod speech;
pub mod tools;
pub mod transcript;
pub mod uninstall;
pub mod upgrade;

pub use error::{Result, SezitError};

/// How to say the name, wherever the app introduces itself.
pub const SAID: &str = "Say it \u{201C}SEZ-it\u{201D}, just like \u{201C}says it\u{201D}.";
