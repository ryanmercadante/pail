//! A single SSH command, run as the remote user. No listener or persistent state.
use pail_core::cli::{sbx, ssh};
use std::process::ExitCode;

fn main() -> ExitCode {
    if !std::env::args_os().skip(1).eq(["inventory"]) {
        eprintln!("Usage: pail-server inventory");
        return ExitCode::from(2);
    }
    let sbx::Cli::Ready { path, .. } = sbx::check() else {
        eprintln!("Check sbx version on this host.");
        return ExitCode::from(ssh::SBX_FAILED);
    };
    let rows = match sbx::list(&path) {
        Ok(rows) => rows,
        Err(message) if message.to_ascii_lowercase().contains("not signed in") => {
            eprintln!("Run sbx login on this host.");
            return ExitCode::from(ssh::SIGNED_OUT);
        }
        Err(_) => {
            eprintln!("Check sbx ls on this host.");
            return ExitCode::from(ssh::SBX_FAILED);
        }
    };
    match ssh::write_inventory(std::io::stdout().lock(), rows) {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::FAILURE,
    }
}
