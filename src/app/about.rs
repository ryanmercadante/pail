//! About Pail, and the Help menu's license and third-party notices.

use super::*;

/// As the app's Info.plist has it, for runs outside the app (`cargo run`).
pub(super) const COPYRIGHT: &str = "Copyright © 2026 Ryan Mercadante. MIT License.";

/// The license and third-party notices the app carries in `Contents/Resources`, where they are.
/// Outside the app there are none, and the debug app has only the license.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Documents {
    pub license: Option<PathBuf>,
    pub notices: Option<PathBuf>,
}

impl Documents {
    /// The running app's.
    pub(super) fn find() -> Documents {
        std::env::current_exe()
            .map(|exe| Documents::beside(&exe))
            .unwrap_or_default()
    }

    /// The documents of the app whose binary is `exe`, at `Pail.app/Contents/MacOS/Pail`.
    pub(super) fn beside(exe: &Path) -> Documents {
        let Some(resources) = exe
            .parent()
            .and_then(Path::parent)
            .map(|contents| contents.join("Resources"))
        else {
            return Documents::default();
        };
        let found = |name: &str| Some(resources.join(name)).filter(|path| path.is_file());
        Documents {
            license: found("LICENSE.txt"),
            notices: found("THIRD_PARTY_NOTICES.txt"),
        }
    }
}

/// What About Pail shows: Pail's version and copyright, and the sbx it found.
pub(super) fn panel(s: &State) -> AboutPanel {
    AboutPanel::new()
        .name("Pail")
        .version(env!("CARGO_PKG_VERSION"))
        // The version is the build: no "(0.1.0)" after it.
        .build("")
        .copyright(COPYRIGHT)
        .credits(credits(&s.cli))
}

fn credits(cli: &Cli) -> String {
    let sbx = match cli {
        Cli::Ready { path, version } => format!("Using sbx {version} at {}.", path.display()),
        Cli::Checking => "Looking for sbx…".into(),
        Cli::Missing => "sbx isn't installed.".into(),
        Cli::Failed { .. } => "sbx didn't say which version it is.".into(),
    };
    format!("{sbx}\n\nThe license and third-party notices are in the Help menu.")
}

/// About Pail, in the Pail menu.
pub(super) fn show_about(s: &mut State, _: &mut Tx) {
    if let Err(e) = panel(s).show() {
        eprintln!("pail: couldn't show About Pail: {e}");
    }
}

/// Help > Pail License: opens it in the app macOS opens text with.
pub(super) fn open_license(s: &mut State, tx: &mut Tx) {
    open_document(s.documents.license.clone(), tx);
}

/// Help > Third-Party Notices.
pub(super) fn open_notices(s: &mut State, tx: &mut Tx) {
    open_document(s.documents.notices.clone(), tx);
}

fn open_document(path: Option<PathBuf>, tx: &mut Tx) {
    if let Some(path) = path
        && let Err(e) = tx.open_path(&path)
    {
        eprintln!("pail: couldn't open {}: {e:?}", path.display());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_documents_the_app_carries() {
        let app = std::env::temp_dir().join(format!(
            "pail test {}-about/Pail.app/Contents",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&app);
        std::fs::create_dir_all(app.join("Resources")).unwrap();
        let exe = app.join("MacOS/Pail");
        assert_eq!(Documents::beside(&exe), Documents::default(), "none yet");
        std::fs::write(app.join("Resources/LICENSE.txt"), "MIT").unwrap();
        assert_eq!(
            Documents::beside(&exe),
            Documents {
                license: Some(app.join("Resources/LICENSE.txt")),
                notices: None
            },
            "the debug app's"
        );
        std::fs::write(app.join("Resources/THIRD_PARTY_NOTICES.txt"), "…").unwrap();
        assert_eq!(
            Documents::beside(&exe).notices,
            Some(app.join("Resources/THIRD_PARTY_NOTICES.txt"))
        );
        assert_eq!(Documents::beside(Path::new("/")), Documents::default());
        let _ = std::fs::remove_dir_all(app.parent().unwrap().parent().unwrap());
    }

    #[test]
    fn credits_name_the_sbx_in_use() {
        let ready = Cli::Ready {
            path: "/opt/homebrew/bin/sbx".into(),
            version: "v0.56.0".into(),
        };
        assert_eq!(
            credits(&ready),
            "Using sbx v0.56.0 at /opt/homebrew/bin/sbx.\n\nThe license and third-party notices are in the Help menu."
        );
        assert!(credits(&Cli::Missing).starts_with("sbx isn't installed."));
    }
}
