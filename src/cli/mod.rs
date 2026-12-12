//! The programs Pail runs: Docker's `sbx`, Rex's `rex`, and the scripts it hands Terminal, and a
//! look at whether a folder is a Git repository. Running a program blocks, so the app does that
//! from background tasks.

pub mod git;
pub mod process;
pub mod rex;
pub mod sbx;
pub mod session;
pub mod shell;
