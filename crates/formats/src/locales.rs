//! Locale codes in file and folder names.

use l10nkit_core::canonical_locale;

/// Canonical BCP 47, accepting only 2–3 letter language subtags (so `package.json` or `strings`
/// are not mistaken for locales).
pub fn strict(code: &str) -> Option<String> {
    let c = canonical_locale(code)?;
    let lang = c.split('-').next()?;
    if (2..=3).contains(&lang.len())
        && lang.bytes().all(|b| b.is_ascii_lowercase())
        && lang != "und"
    {
        Some(c)
    } else {
        None
    }
}

/// Android/Compose resource folder → locale. `Some(None)` is the default `values` folder; `None`
/// means the folder is not a (pure) locale qualifier. Legacy `iw`, `in`, `ji` are accepted.
pub fn from_values_dir(dir: &str) -> Option<Option<String>> {
    if dir == "values" {
        return Some(None);
    }
    let q = dir.strip_prefix("values-")?;
    if let Some(b) = q.strip_prefix("b+") {
        if b.is_empty() || b.contains('-') {
            return None;
        }
        return strict(&b.replace('+', "-")).map(Some);
    }
    let mut parts = q.split('-');
    let lang = parts.next()?;
    if !(2..=3).contains(&lang.len()) || !lang.bytes().all(|b| b.is_ascii_lowercase()) {
        return None;
    }
    let lang = match lang {
        "iw" => "he",
        "in" => "id",
        "ji" => "yi",
        l => l,
    };
    let code = match (parts.next(), parts.next()) {
        (None, _) => lang.to_string(),
        (Some(r), None) => {
            let region = r.strip_prefix('r')?;
            if region.len() != 2 || !region.bytes().all(|b| b.is_ascii_uppercase()) {
                return None;
            }
            format!("{lang}-{region}")
        }
        _ => return None,
    };
    strict(&code).map(Some)
}

/// Locale → Android/Compose resource folder. Android writes the legacy codes `iw`, `in`, `ji`,
/// which every Android version understands; Compose writes the modern ones.
pub fn to_values_dir(locale: Option<&str>, legacy: bool) -> String {
    let Some(loc) = locale else {
        return "values".into();
    };
    let parts: Vec<&str> = loc.split('-').collect();
    let lang = match (parts[0], legacy) {
        ("he", true) => "iw",
        ("id", true) => "in",
        ("yi", true) => "ji",
        (l, _) => l,
    };
    match parts.len() {
        1 => format!("values-{lang}"),
        2 if parts[1].len() == 2 && parts[1].bytes().all(|b| b.is_ascii_uppercase()) => {
            format!("values-{lang}-r{}", parts[1])
        }
        _ => format!("values-b+{}+{}", lang, parts[1..].join("+")),
    }
}

/// Flutter/ARB spelling: `pt_BR`, `zh_Hans`.
pub fn underscore(loc: &str) -> String {
    loc.replace('-', "_")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_dirs() {
        assert_eq!(from_values_dir("values"), Some(None));
        assert_eq!(from_values_dir("values-pt-rBR"), Some(Some("pt-BR".into())));
        assert_eq!(
            from_values_dir("values-b+sr+Latn"),
            Some(Some("sr-Latn".into()))
        );
        assert_eq!(from_values_dir("values-iw"), Some(Some("he".into())));
        assert_eq!(from_values_dir("values-night"), None);
        assert_eq!(from_values_dir("values-v21"), None);
        assert_eq!(from_values_dir("values-fr-night"), None);
        assert_eq!(to_values_dir(Some("pt-BR"), true), "values-pt-rBR");
        assert_eq!(to_values_dir(Some("zh-Hans"), true), "values-b+zh+Hans");
        assert_eq!(to_values_dir(Some("he"), true), "values-iw");
        assert_eq!(to_values_dir(Some("he"), false), "values-he");
        assert_eq!(to_values_dir(Some("es-419"), false), "values-b+es+419");
        assert_eq!(strict("package"), None);
        assert_eq!(strict("pt_BR").as_deref(), Some("pt-BR"));
    }
}
