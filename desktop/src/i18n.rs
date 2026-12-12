use nsh_core::i18n::Translations;
use snout::i18n::Lang;
use std::sync::LazyLock;

pub const CATALOG: &str = include_str!("../locales/app.json");

static MESSAGES: LazyLock<Translations> =
    LazyLock::new(|| Translations::from_json(CATALOG).expect("valid desktop translations"));

pub fn locale(lang: Lang) -> &'static str {
    match lang {
        Lang::Zh => "zh-CN",
        Lang::En => "en",
    }
}

pub fn message(lang: Lang, key: &str) -> String {
    MESSAGES.translate(locale(lang), key, &[])
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn both_languages_cover_the_same_messages() {
        let catalog: BTreeMap<String, BTreeMap<String, String>> =
            serde_json::from_str(CATALOG).unwrap();
        assert!(catalog["en"].keys().eq(catalog["zh-CN"].keys()));
        for lang in [Lang::En, Lang::Zh] {
            for (key, value) in &catalog[locale(lang)] {
                assert!(!value.trim().is_empty());
                assert_eq!(&message(lang, key), value);
            }
        }
    }
}
