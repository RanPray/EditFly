//! UI language. Source strings are Indonesian; English is used for every other phone language.
use std::sync::atomic::{AtomicU8, Ordering};

static LANG: AtomicU8 = AtomicU8::new(0); // 0 = Indonesian, 1 = English

pub fn set_from_locale(code: &str) {
    let id = code.to_ascii_lowercase().starts_with("id") || code.to_ascii_lowercase().starts_with("in");
    LANG.store(if id { 0 } else { 1 }, Ordering::Relaxed);
}

pub fn tr(s: &str) -> &str {
    if LANG.load(Ordering::Relaxed) == 0 { return s; }
    EN.iter().find(|(k, _)| *k == s).map(|(_, v)| *v).unwrap_or(s)
}

const EN: &[(&str, &str)] = &[
    ("Pengaturan", "Settings"),
    ("Buat sesuatu", "Make something"),
    ("yang bergerak.", "that moves."),
    ("Proyek baru", "New project"),
    ("Pilih foto & video untuk mulai edit", "Pick photos & videos to start editing"),
    ("Impor", "Import"),
    ("Kanvas", "Canvas"),
    ("Proyek", "Projects"),
    ("Belum ada proyek", "No projects yet"),
    ("Tekan \u{201C}Proyek baru\u{201D} atau coba template.", "Tap \u{201C}New project\u{201D} or try a template."),
    ("Coba template", "Try a template"),
    ("Semua", "All"),
    ("Teks", "Text"),
    ("Slideshow Halus", "Smooth Slideshow"),
    ("Teks Kinetik", "Kinetic Text"),
    ("Zoom Wajah", "Face Zoom"),
    ("Gepeng Pelan", "Slow Squash"),
    ("3 foto · musik", "3 photos · music"),
    ("5 foto", "5 photos"),
    ("2 foto", "2 photos"),
    ("1 foto", "1 photo"),
    ("1 foto · AI", "1 photo · AI"),
    ("teks saja", "text only"),
    ("Tampilan", "Appearance"),
    ("Bahasa", "Language"),
    ("Ikuti HP", "Phone default"),
    ("Kaca", "Glass"),
    ("Sedang", "Medium"),
    ("Kurangi gerakan", "Reduce motion"),
    ("Mati", "Off"),
    ("Ekspor", "Export"),
    ("Resolusi default", "Default resolution"),
    ("Tentang", "About"),
    ("Kontributor", "Contributors"),
    ("Dibuat dengan", "Built with"),
    ("Editor sedang dipindah ke Rust — segera hadir", "The editor is moving to Rust — coming soon"),
];
