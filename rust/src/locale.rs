//! Windows display-language helpers shared by the app, launcher and installer.
//!
//! Everything that is shown to the user (YouTube Music language, native
//! labels, setup and uninstall) follows the Windows display language, not the
//! regional format.

use std::sync::OnceLock;

fn utf16_string(buffer: &[u16], written: i32) -> Option<String> {
    if written <= 0 {
        return None;
    }
    let len = (written as usize).saturating_sub(1).min(buffer.len());
    let value = String::from_utf16_lossy(&buffer[..len]);
    if value.is_empty() {
        None
    } else {
        Some(value)
    }
}

/// Locale name of the Windows display language, e.g. `tr-TR` or `en-US`.
///
/// Falls back to the user locale and finally `en-US` if the API fails.
pub fn display_locale() -> &'static str {
    static LOCALE: OnceLock<String> = OnceLock::new();
    LOCALE
        .get_or_init(|| {
            use windows_sys::Win32::Globalization::{
                GetUserDefaultLocaleName, GetUserDefaultUILanguage, LCIDToLocaleName,
            };

            let lang = unsafe { GetUserDefaultUILanguage() } as u32;
            if lang != 0 {
                let mut buffer = [0u16; 85];
                let written = unsafe {
                    LCIDToLocaleName(lang, buffer.as_mut_ptr(), buffer.len() as i32, 0)
                };
                if let Some(locale) = utf16_string(&buffer, written) {
                    return locale;
                }
            }

            let mut buffer = [0u16; 85];
            let written =
                unsafe { GetUserDefaultLocaleName(buffer.as_mut_ptr(), buffer.len() as i32) };
            if let Some(locale) = utf16_string(&buffer, written) {
                return locale;
            }

            "en-US".to_string()
        })
        .as_str()
}

/// Primary language subtag of a locale, e.g. `tr` for `tr-TR`.
pub fn primary_language(locale: &str) -> &str {
    locale
        .split(['-', '_'])
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or("en")
}

/// Primary language subtag of the Windows display language.
pub fn display_primary() -> &'static str {
    primary_language(display_locale())
}

/// True when Windows runs with Turkish as its display language.
pub fn turkish() -> bool {
    display_primary().eq_ignore_ascii_case("tr")
}

/// Pick the text for the Windows display language.
///
/// Turkish uses the Turkish string supplied by the call site; English is the
/// base language and every other Windows display language is looked up in the
/// shared translation tables (falling back to English when unavailable).
pub fn localize(tr: &'static str, en: &'static str) -> &'static str {
    if turkish() {
        tr
    } else {
        crate::i18n::lookup(display_locale(), en).unwrap_or(en)
    }
}

/// Fill `{}` placeholders in a translation template with the supplied values.
#[allow(dead_code)]
pub fn format_localized(tr: &'static str, en: &'static str, args: &[&str]) -> String {
    crate::i18n::fill_template(localize(tr, en), args)
}

/// YouTube Music `hl` value matching the Windows display language.
///
/// Most languages use their primary subtag; Chinese and Portuguese need the
/// region-qualified codes understood by YouTube.
#[allow(dead_code)]
pub fn youtube_hl() -> &'static str {
    youtube_hl_for(display_locale())
}

/// YouTube Music `hl` value for an explicit locale.
pub fn youtube_hl_for(locale: &str) -> &str {
    let lower = locale.to_ascii_lowercase();
    if lower == "zh-cn"
        || lower.starts_with("zh-hans")
        || lower.starts_with("zh-sg")
        || lower.starts_with("zh-my")
    {
        return "zh-CN";
    }
    if lower == "zh-tw"
        || lower == "zh-hk"
        || lower == "zh-mo"
        || lower.starts_with("zh-hant")
    {
        return "zh-TW";
    }
    if lower == "pt-pt" {
        return "pt-PT";
    }
    let primary = primary_language(locale);
    if matches!(primary, "nb" | "nn" | "no") {
        return "no";
    }
    primary
}

/// HTTP `Accept-Language` value matching the Windows display language.
#[allow(dead_code)]
pub fn accept_language() -> String {
    let locale = display_locale();
    let primary = primary_language(locale);
    if primary == locale {
        locale.to_string()
    } else {
        format!("{locale},{primary};q=0.9")
    }
}

/// Locale used for CEF's UI resource packs.
///
/// Chromium ships language-only packs for most languages (`tr.pak`) and
/// full-locale packs for a few (`en-US.pak`), so fall back to the primary
/// subtag when the full locale has no pack next to the executable.
#[allow(dead_code)]
pub fn cef_locale() -> String {
    let locale = display_locale();
    let candidates = cef_locale_candidates(locale);

    if let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|parent| parent.join("locales")))
    {
        for candidate in &candidates {
            if dir.join(format!("{candidate}.pak")).exists() {
                return candidate.clone();
            }
        }
    }

    locale.to_string()
}

/// CEF locale pack candidates for an explicit locale, best match first.
pub fn cef_locale_candidates(locale: &str) -> Vec<String> {
    let lower = locale.to_ascii_lowercase();
    let primary = primary_language(locale);

    let mut candidates: Vec<String> = vec![locale.to_string()];
    let mut add = |candidate: &str| {
        if !candidates
            .iter()
            .any(|existing| existing.eq_ignore_ascii_case(candidate))
        {
            candidates.push(candidate.to_string());
        }
    };
    if lower.starts_with("zh-hans")
        || lower == "zh-cn"
        || lower.starts_with("zh-sg")
        || lower.starts_with("zh-my")
    {
        add("zh-CN");
    } else if lower.starts_with("zh-hant")
        || lower == "zh-tw"
        || lower == "zh-hk"
        || lower == "zh-mo"
    {
        add("zh-TW");
    } else if primary == "pt" {
        if lower == "pt-pt" {
            add("pt-PT");
        } else {
            add("pt-BR");
        }
    } else if primary == "sr" && (lower.contains("latn") || lower.contains("latin")) {
        add("sr-Latn");
    }
    if primary != locale {
        add(primary);
    }
    add("en-US");
    drop(add);
    candidates
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn youtube_language_mapping() {
        assert_eq!(youtube_hl_for("tr-TR"), "tr");
        assert_eq!(youtube_hl_for("en-US"), "en");
        assert_eq!(youtube_hl_for("zh-CN"), "zh-CN");
        assert_eq!(youtube_hl_for("zh-SG"), "zh-CN");
        assert_eq!(youtube_hl_for("zh-Hans-CN"), "zh-CN");
        assert_eq!(youtube_hl_for("zh-TW"), "zh-TW");
        assert_eq!(youtube_hl_for("zh-HK"), "zh-TW");
        assert_eq!(youtube_hl_for("zh-Hant-TW"), "zh-TW");
        assert_eq!(youtube_hl_for("pt-BR"), "pt");
        assert_eq!(youtube_hl_for("pt-PT"), "pt-PT");
        assert_eq!(youtube_hl_for("nb-NO"), "no");
        assert_eq!(youtube_hl_for("nn-NO"), "no");
        assert_eq!(youtube_hl_for("es-MX"), "es");
    }

    #[test]
    fn cef_locale_candidates_resolve_variants() {
        assert_eq!(
            cef_locale_candidates("zh-HK"),
            vec!["zh-HK", "zh-TW", "zh", "en-US"]
        );
        assert_eq!(
            cef_locale_candidates("pt-PT"),
            vec!["pt-PT", "pt", "en-US"]
        );
        assert_eq!(
            cef_locale_candidates("pt-BR"),
            vec!["pt-BR", "pt", "en-US"]
        );
        assert_eq!(
            cef_locale_candidates("sr-Latn-RS"),
            vec!["sr-Latn-RS", "sr-Latn", "sr", "en-US"]
        );
        assert_eq!(cef_locale_candidates("tr-TR"), vec!["tr-TR", "tr", "en-US"]);
        assert_eq!(cef_locale_candidates("ca-ES"), vec!["ca-ES", "ca", "en-US"]);
    }
}
