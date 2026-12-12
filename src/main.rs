//! Pail: a native macOS manager for local Docker Sandboxes. Pick a folder, start a coding agent in
//! a sandbox on it, and come back to the same sandbox later. `app` holds the state and what each
//! action does, `ui` draws it, and `cli` runs `sbx`, `rex` and Terminal.

#![forbid(unsafe_code)]

mod agent;
mod app;
mod cli;
mod env_file;
mod policy;
mod sandbox;
mod ui;

fn main() {
    app::run();
}
