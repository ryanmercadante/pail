//! The programs Pail runs: Docker's `sbx`, Rex's `rex`, the scripts it hands Terminal, and
//! `sysctl` for this Mac's memory; and a look at whether a folder is a Git repository. Running a
//! program blocks, so the app does that from background tasks.

pub mod git;
#[cfg(target_os = "macos")]
pub mod host;
mod process;
pub mod rex;
pub mod sbx;
pub mod session;
pub mod shell;
pub mod ssh;
