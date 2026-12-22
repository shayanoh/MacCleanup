//! Are the installed apps up to date? Three sources: Homebrew casks (brew
//! itself), the Mac App Store (Apple's public lookup) and each app's own
//! Sparkle feed. Nothing here installs anything.

pub mod appstore;
pub mod brew;
pub mod fetch;
pub mod sparkle;
pub mod version;

/// Where a newer version comes from, and so what the page can do about it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    /// `brew upgrade --cask <token>`, through the review.
    Brew { token: String },
    /// A `macappstore://` link to open.
    AppStore { url: String },
    /// The app updates itself; its release notes, if it gave a link.
    Sparkle { notes: Option<String> },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    Update {
        newest: String,
        source: Source,
    },
    Current,
    /// Why nothing can be said.
    NotChecked(String),
}
