//! Pail: a native macOS manager for local Docker Sandboxes. Pick a folder, start a coding agent in
//! a sandbox on it, and come back to the same sandbox later. `app` holds the state and what each
//! action does, `ui` draws it, and `pail_core::cli` runs `sbx`, `rex` and Terminal.

#![forbid(unsafe_code)]

mod app;
mod ui;

fn main() {
    app::run();
}
