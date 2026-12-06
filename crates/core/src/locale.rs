//! Locale codes (canonical BCP 47) and CLDR plural categories.

use icu_locale_core::Locale;
use icu_plurals::{PluralCategory, PluralRuleType, PluralRules};

/// Canonical BCP 47 form of a locale code (`pt_br` → `pt-BR`, `zh-hans` → `zh-Hans`).
/// Returns `None` when the code is not a well-formed language tag.
pub fn canonical_locale(code: &str) -> Option<String> {
    let code = code.trim().replace('_', "-");
    if code.is_empty() || code.len() > 64 {
        return None;
    }
    let loc: Locale = code.parse().ok()?;
    if loc.id.language.is_unknown() {
        return None;
    }
    Some(loc.to_string())
}

/// True when `code` is already canonical.
pub fn is_canonical_locale(code: &str) -> bool {
    canonical_locale(code).as_deref() == Some(code)
}

/// The cardinal plural categories CLDR requires for a locale, in the order
/// `zero one two few many other`. Falls back to `one other` for unknown locales.
pub fn plural_categories(code: &str) -> Vec<&'static str> {
    let Ok(loc) = code.replace('_', "-").parse::<Locale>() else {
        return vec!["one", "other"];
    };
    let Ok(rules) = PluralRules::try_new((&loc).into(), PluralRuleType::Cardinal.into()) else {
        return vec!["one", "other"];
    };
    let present: Vec<PluralCategory> = rules.categories().collect();
    [
        (PluralCategory::Zero, "zero"),
        (PluralCategory::One, "one"),
        (PluralCategory::Two, "two"),
        (PluralCategory::Few, "few"),
        (PluralCategory::Many, "many"),
        (PluralCategory::Other, "other"),
    ]
    .into_iter()
    .filter(|(c, _)| present.contains(c))
    .map(|(_, s)| s)
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonicalizes() {
        assert_eq!(canonical_locale("pt_br").as_deref(), Some("pt-BR"));
        assert_eq!(canonical_locale("zh-hans").as_deref(), Some("zh-Hans"));
        assert_eq!(canonical_locale("EN").as_deref(), Some("en"));
        assert_eq!(canonical_locale("sr-Latn").as_deref(), Some("sr-Latn"));
        assert_eq!(canonical_locale("not a locale"), None);
        assert_eq!(canonical_locale("../x"), None);
        assert!(is_canonical_locale("fr"));
        assert!(!is_canonical_locale("pt_BR"));
    }

    #[test]
    fn plurals() {
        assert_eq!(plural_categories("en"), vec!["one", "other"]);
        assert_eq!(plural_categories("ja"), vec!["other"]);
        assert_eq!(
            plural_categories("ar"),
            vec!["zero", "one", "two", "few", "many", "other"]
        );
        assert_eq!(plural_categories("ru"), vec!["one", "few", "many", "other"]);
    }
}
