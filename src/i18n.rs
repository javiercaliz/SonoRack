//! Idioma de la interfaz: español o inglés.
//!
//! Cada texto visible se escribe como `tr("español", "english")`. El idioma elegido se guarda en el
//! estado; la primera vez se toma el de Windows (español si Windows está en español, si no inglés).

use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

static ENGLISH: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    Es,
    En,
}

impl Lang {
    pub fn code(self) -> &'static str {
        match self {
            Lang::Es => "es",
            Lang::En => "en",
        }
    }

    pub fn from_code(code: &str) -> Option<Lang> {
        match code {
            "es" => Some(Lang::Es),
            "en" => Some(Lang::En),
            _ => None,
        }
    }
}

pub fn set(lang: Lang) {
    ENGLISH.store(lang == Lang::En, Relaxed);
}

pub fn current() -> Lang {
    if english() {
        Lang::En
    } else {
        Lang::Es
    }
}

pub fn english() -> bool {
    ENGLISH.load(Relaxed)
}

/// El texto en el idioma actual.
pub fn tr(es: &'static str, en: &'static str) -> &'static str {
    if english() {
        en
    } else {
        es
    }
}

/// Idioma de Windows: español si el idioma de la interfaz es español, si no inglés.
pub fn system() -> Lang {
    #[cfg(windows)]
    {
        // LANGID: los 10 bits bajos son el idioma principal; 0x0A = español (cualquier país).
        let id = unsafe { windows::Win32::Globalization::GetUserDefaultUILanguage() };
        if id & 0x3ff == 0x0a {
            Lang::Es
        } else {
            Lang::En
        }
    }
    #[cfg(not(windows))]
    {
        Lang::Es
    }
}

/// Nombre visible de un preset de fábrica (los guardados conservan su nombre en español).
pub fn preset_label(name: &str) -> &str {
    if !english() {
        return name;
    }
    match name {
        "Balada" => "Ballad",
        "Catedral" => "Cathedral",
        "Eco espacial" => "Space Echo",
        "Pop brillante" => "Bright Pop",
        "Sin efectos" => "No Effects",
        other => other,
    }
}
