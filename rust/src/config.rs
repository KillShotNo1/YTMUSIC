//! Persisted settings and locale helpers.

pub const APP_ID: &str = "YTMusic";
pub const MEDIA_NAME: &str = "YTMusic";
pub const APP_DISPLAY_NAME: &str = "YTMusic";

pub const VERSION: &str = "2.0.0";

/// The page that the desktop app wraps.
pub const START_URL: &str = "https://music.youtube.com/";

pub fn version() -> &'static str {
    VERSION
}

/// True when Windows runs with Turkish as its display language.
pub fn turkish() -> bool {
    crate::locale::turkish()
}

/// Pick the text for the Windows display language.
pub fn localize(tr: &'static str, en: &'static str) -> &'static str {
    crate::locale::localize(tr, en)
}

/// Fill `{}` placeholders in a localized template.
pub fn format_localized(tr: &'static str, en: &'static str, args: &[&str]) -> String {
    crate::locale::format_localized(tr, en, args)
}

/// Locale reported by Windows, e.g. `tr-TR` or `en-US`.
///
/// This follows the Windows display language, matching the native UI.
pub fn system_locale() -> String {
    crate::locale::display_locale().to_string()
}

/// Primary language subtag of a locale, e.g. `tr` for `tr-TR`.
pub fn primary_language(locale: &str) -> &str {
    crate::locale::primary_language(locale)
}

/// Force the Windows display language on a YouTube Music URL.
fn with_language(url: &str, lang: &str) -> String {
    let (before_fragment, fragment) = match url.split_once('#') {
        Some((before, after)) => (before, Some(after)),
        None => (url, None),
    };
    let (base, query) = match before_fragment.split_once('?') {
        Some((before, after)) => (before, Some(after)),
        None => (before_fragment, None),
    };

    let mut parts = Vec::new();
    if let Some(query) = query {
        for part in query.split('&') {
            if !part.is_empty() && !part.starts_with("hl=") {
                parts.push(part.to_string());
            }
        }
    }
    // Keep `hl` last so track URLs still start with `watch?v=`.
    parts.push(format!("hl={lang}"));

    let mut out = format!("{base}?{}", parts.join("&"));
    if let Some(fragment) = fragment {
        out.push('#');
        out.push_str(fragment);
    }
    out
}

/// Startup URL with the system language forced as the YouTube Music UI language.
pub fn startup_url() -> String {
    let hl = crate::locale::youtube_hl();
    if let Some(track) = crate::session::startup_track() {
        return with_language(&track, &hl);
    }
    format!("{}?hl={}", START_URL, hl)
}

/// HTTP `Accept-Language` value matching the system locale, e.g. `tr-TR,tr;q=0.9`.
pub fn accept_language() -> String {
    crate::locale::accept_language()
}

/// Locale used for CEF's UI resource packs.
pub fn cef_locale() -> String {
    crate::locale::cef_locale()
}

/// Help menu addresses. Opened in the default browser.
pub const URL_TERMS: &str = "https://www.youtube.com/t/terms";
pub const URL_PRIVACY: &str = "https://policies.google.com/privacy";
pub const URL_HELP: &str = "https://support.google.com/youtubemusic";
pub const URL_FEEDBACK: &str = "https://github.com/KillShotNo1/YTMUSIC/issues";
