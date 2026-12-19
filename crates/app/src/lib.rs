//! Kuro: interface and system integration.

pub mod app;
pub mod backend;
pub mod cbr;
pub mod cbz;
pub mod confetti;
pub mod epub;
pub mod folder;
pub mod format;
pub mod i18n;
pub mod icon;
pub mod icons;
#[cfg(windows)]
pub mod kioku_login;
pub mod pdf;
pub mod system;
pub mod textures;
pub mod theme;
pub mod ui;
pub mod widgets;

/// Kuro's home page; the privacy policy is `privacy.html` beside it.
pub const WEBSITE: &str = "https://simdrom.github.io/kuro/";

/// Whether this is a local development build rather than an official release.
pub const fn is_debug() -> bool {
    cfg!(debug_assertions)
}

/// Window title: "Kuro", marked as DEBUG in a local development build.
pub const fn window_title() -> &'static str {
    if is_debug() { "Kuro (DEBUG)" } else { "Kuro" }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn title_is_marked_only_in_debug_builds() {
        assert_eq!(window_title().contains("DEBUG"), cfg!(debug_assertions));
        assert!(window_title().starts_with("Kuro"));
    }
}
