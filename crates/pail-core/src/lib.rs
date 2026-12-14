//! Pail's sandbox model, network policy and adapters for local command-line tools.
//! The desktop app runs blocking calls on background threads.

#![forbid(unsafe_code)]

pub mod agent;
pub mod cli;
pub mod env_file;
pub mod policy;
pub mod sandbox;
pub mod source;
