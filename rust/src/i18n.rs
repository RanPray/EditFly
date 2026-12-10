//! UI language. Source strings in the code are Indonesian; `assets/i18n/<code>.txt` holds one
//! translation per line as `source<TAB>translation`. The phone's language is the default; Settings
//! can override it (saved in the app's data folder).
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::OnceLock;

/// Code and native name; index 0 is the source language.
pub const LANGS: [(&str, &str); 16] = [
    ("id", "Bahasa Indonesia"), ("en", "English"), ("es", "Español"), ("pt", "Português"), ("fr", "Français"), ("de", "Deutsch"),
    ("ru", "Русский"), ("tr", "Türkçe"), ("vi", "Tiếng Việt"), ("th", "ไทย"), ("hi", "हिन्दी"), ("ms", "Bahasa Melayu"),
    ("fil", "Filipino"), ("ja", "日本語"), ("ko", "한국어"), ("zh", "中文"),
];

const FILES: [&str; 15] = [
    include_str!("../assets/i18n/en.txt"), include_str!("../assets/i18n/es.txt"), include_str!("../assets/i18n/pt.txt"),
    include_str!("../assets/i18n/fr.txt"), include_str!("../assets/i18n/de.txt"), include_str!("../assets/i18n/ru.txt"),
    include_str!("../assets/i18n/tr.txt"), include_str!("../assets/i18n/vi.txt"), include_str!("../assets/i18n/th.txt"),
    include_str!("../assets/i18n/hi.txt"), include_str!("../assets/i18n/ms.txt"), include_str!("../assets/i18n/fil.txt"),
    include_str!("../assets/i18n/ja.txt"), include_str!("../assets/i18n/ko.txt"), include_str!("../assets/i18n/zh.txt"),
];

static LANG: AtomicUsize = AtomicUsize::new(0);

fn tables() -> &'static Vec<HashMap<&'static str, &'static str>> {
    static T: OnceLock<Vec<HashMap<&'static str, &'static str>>> = OnceLock::new();
    T.get_or_init(|| FILES.iter().map(|f| f.lines().filter_map(|l| l.split_once('\t')).collect()).collect())
}

pub fn tr(s: &str) -> &str {
    let l = LANG.load(Ordering::Relaxed);
    if l == 0 { return s; }
    tables()[l - 1].get(s).copied().unwrap_or(s)
}

pub fn current() -> usize { LANG.load(Ordering::Relaxed) }
pub fn name() -> &'static str { LANGS[current()].1 }
pub fn set(i: usize) { LANG.store(i.min(LANGS.len() - 1), Ordering::Relaxed); }

/// Phone locale ("pt-BR", "in_ID", "zh-Hans" ...) to a language; a saved choice wins.
pub fn set_from_locale(code: &str) {
    let c = code.to_ascii_lowercase().replace('_', "-");
    let base = c.split('-').next().unwrap_or("");
    let base = match base { "in" => "id", "tl" => "fil", "nb" | "nn" => "en", b => b };
    set(LANGS.iter().position(|l| l.0 == base).unwrap_or(1));
    if let Ok(saved) = std::fs::read_to_string(crate::data_dir().join("lang")) {
        if let Some(i) = LANGS.iter().position(|l| l.0 == saved.trim()) { set(i); }
    }
}

pub fn save() { let _ = std::fs::write(crate::data_dir().join("lang"), LANGS[current()].0); }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_language_covers_every_string() {
        let keys: Vec<&str> = FILES[0].lines().filter_map(|l| l.split_once('\t').map(|p| p.0)).collect();
        for (i, f) in FILES.iter().enumerate() {
            let t = &tables()[i];
            let missing: Vec<_> = keys.iter().filter(|k| !t.contains_key(*k)).collect();
            assert!(missing.is_empty(), "{} misses {:?}", LANGS[i + 1].0, missing);
            assert!(f.lines().all(|l| l.contains('\t')), "{} has a line without a tab", LANGS[i + 1].0);
        }
        set(1);
        assert_eq!(tr("Batal"), "Cancel");
        set(0);
    }
}
