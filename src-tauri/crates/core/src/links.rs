//! The only web pages FrameCulprit opens (in the user's browser, on a click). The UI names one; it can't pass a URL.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Public repository that hosts the source, installers, release notes and bug reports.
pub const RELEASES_REPO: &str = "https://github.com/rocketman6196-create/frameculprit";
/// The project's home page, on Cloudflare Pages.
pub const WEBSITE: &str = "https://frameculprit.pages.dev/";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum Link {
    Website,
    /// Report a problem: a new issue on the public repository.
    Issues,
    /// Every version and its release notes.
    Releases,
}

impl Link {
    pub const ALL: [Link; 3] = [Link::Website, Link::Issues, Link::Releases];

    /// The address, or `None` for a page that doesn't exist yet.
    pub fn url(self) -> Option<String> {
        match self {
            Link::Website => Some(WEBSITE.into()),
            Link::Issues => Some(format!("{RELEASES_REPO}/issues/new/choose")),
            Link::Releases => Some(format!("{RELEASES_REPO}/releases")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_link_is_https() {
        for l in Link::ALL {
            assert!(l.url().is_some_and(|u| u.starts_with("https://")), "{l:?}");
        }
    }
}
