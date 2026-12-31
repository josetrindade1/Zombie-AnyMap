//! Two interface languages. The mod picks one (from the game's own language) and every label goes through [`tr`].

use std::sync::atomic::{AtomicBool, Ordering};

static PORTUGUESE: AtomicBool = AtomicBool::new(false);

pub fn set_portuguese(on: bool) {
    PORTUGUESE.store(on, Ordering::Relaxed);
}

pub fn is_portuguese() -> bool {
    PORTUGUESE.load(Ordering::Relaxed)
}

/// Portuguese or English, according to the current language.
pub fn tr<'a>(pt: &'a str, en: &'a str) -> &'a str {
    if is_portuguese() {
        pt
    } else {
        en
    }
}

/// Is this culture code (`pt`, `pt-BR`, `en-US`...) Portuguese?
pub fn culture_is_portuguese(code: &str) -> bool {
    let c = code.trim().to_ascii_lowercase();
    c == "pt" || c.starts_with("pt-") || c.starts_with("pt_")
}
