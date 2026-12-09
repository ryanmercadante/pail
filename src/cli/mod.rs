//! The programs Pail runs: Docker's `sbx`, Rex's `rex`, and the scripts it hands Terminal. Everything
//! here blocks, so the app calls it from background tasks.

pub mod process;
pub mod rex;
pub mod sbx;
pub mod session;
pub mod shell;
