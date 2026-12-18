//! Guardado del estado y de los presets del usuario en %APPDATA%\SonoRack.

use crate::params::{Preset, Settings};
use crate::recorder::RecMode;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

fn dir() -> Option<PathBuf> {
    let base = dirs::config_dir()?;
    let d = base.join("SonoRack");
    if !d.exists() {
        // Antes el programa se llamaba VoiceStudio: traemos la configuración y los presets.
        let old = base.join("VoiceStudio");
        std::fs::create_dir_all(&d).ok()?;
        for file in ["estado.json", "presets.json"] {
            let _ = std::fs::copy(old.join(file), d.join(file));
        }
    }
    std::fs::create_dir_all(&d).ok()?;
    Some(d)
}

#[derive(Serialize, Deserialize)]
#[serde(default)]
pub struct AppState {
    pub settings: Settings,
    pub input: Option<String>,
    pub output: Option<String>,
    pub track_db: f32,
    pub preset: String,
    pub input_channel: u32,
    pub tuner_on: bool,
    pub folded: Vec<String>,
    pub zoom: f32,
    pub rec_mode: RecMode,
    /// "es" o "en"; vacío: el idioma de Windows.
    pub lang: String,
}

impl Default for AppState {
    fn default() -> Self {
        Self {
            settings: Settings::default(), input: None, output: None, track_db: -6.0, preset: "Natural".into(),
            input_channel: 0,
            tuner_on: true,
            folded: Vec::new(),
            zoom: 1.0,
            rec_mode: RecMode::Mix,
            lang: String::new(),
        }
    }
}

fn read_json<T: for<'de> Deserialize<'de>>(file: &str) -> Option<T> {
    let text = std::fs::read_to_string(dir()?.join(file)).ok()?;
    serde_json::from_str(&text).ok()
}

fn write_json<T: Serialize>(file: &str, value: &T) {
    if let (Some(d), Ok(text)) = (dir(), serde_json::to_string_pretty(value)) {
        let _ = std::fs::write(d.join(file), text);
    }
}

pub fn load_state() -> AppState {
    let mut s: AppState = read_json("estado.json").unwrap_or_default();
    // Códigos de unidad de la versión anterior (VS-xxx).
    for code in &mut s.folded {
        if let Some(rest) = code.strip_prefix("VS-") {
            *code = format!("SR-{rest}");
        }
    }
    s
}

pub fn save_state(s: &AppState) {
    write_json("estado.json", s);
}

pub fn load_presets() -> Vec<Preset> {
    read_json("presets.json").unwrap_or_default()
}

pub fn save_presets(p: &[Preset]) {
    write_json("presets.json", &p);
}

// ---------------------------------------------------------------- Exportar / importar

/// Extensión de los archivos de presets para compartir.
pub const PRESET_EXT: &str = "srpreset";

#[derive(Serialize, Deserialize)]
struct PresetFile {
    app: String,
    version: u32,
    presets: Vec<Preset>,
}

pub fn export_presets(path: &std::path::Path, presets: &[Preset]) -> Result<(), String> {
    let file = PresetFile { app: "SonoRack".into(), version: 1, presets: presets.to_vec() };
    let text = serde_json::to_string_pretty(&file).map_err(|e| e.to_string())?;
    std::fs::write(path, text).map_err(|e| format!("{}: {e}", crate::i18n::tr("No se pudo guardar", "Could not save")))
}

/// Lee un archivo de presets. Acepta el formato de exportación, una lista de presets
/// (como `presets.json`) o un preset suelto.
pub fn import_presets(path: &std::path::Path) -> Result<Vec<Preset>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", crate::i18n::tr("No se pudo abrir", "Could not open")))?;
    let presets = if let Ok(f) = serde_json::from_str::<PresetFile>(&text) {
        f.presets
    } else if let Ok(v) = serde_json::from_str::<Vec<Preset>>(&text) {
        v
    } else if let Ok(p) = serde_json::from_str::<Preset>(&text) {
        vec![p]
    } else {
        return Err(crate::i18n::tr("El archivo no es un preset de SonoRack", "The file is not a SonoRack preset").into());
    };
    let presets: Vec<Preset> = presets.into_iter().filter(|p| !p.name.trim().is_empty()).collect();
    if presets.is_empty() {
        return Err(crate::i18n::tr("El archivo no tiene presets", "The file has no presets").into());
    }
    Ok(presets)
}

/// Nombre libre para un preset importado: agrega " (2)", " (3)"… si ya existe.
pub fn unique_name(name: &str, taken: &[&str]) -> String {
    let name = name.trim();
    if !taken.contains(&name) {
        return name.to_string();
    }
    (2..)
        .map(|i| format!("{name} ({i})"))
        .find(|n| !taken.contains(&n.as_str()))
        .unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exportar_e_importar_presets() {
        let dir = std::env::temp_dir().join(format!("sonorack-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut s = Settings::default();
        s.reverb_mix = 0.42;
        let presets = vec![Preset { name: "Mi voz".into(), settings: s }, Preset { name: "Otra".into(), settings: Settings::default() }];

        let f = dir.join("a.srpreset");
        export_presets(&f, &presets).unwrap();
        let back = import_presets(&f).unwrap();
        assert_eq!(back.len(), 2);
        assert_eq!(back[0].name, "Mi voz");
        assert_eq!(back[0].settings, presets[0].settings);

        // Un preset suelto y una lista también se aceptan.
        let g = dir.join("b.json");
        std::fs::write(&g, serde_json::to_string(&presets[0]).unwrap()).unwrap();
        assert_eq!(import_presets(&g).unwrap().len(), 1);
        std::fs::write(&g, serde_json::to_string(&presets).unwrap()).unwrap();
        assert_eq!(import_presets(&g).unwrap().len(), 2);

        // Basura: error claro.
        std::fs::write(&g, "hola").unwrap();
        assert!(import_presets(&g).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn nombres_repetidos() {
        assert_eq!(unique_name("Rock", &["Pop"]), "Rock");
        assert_eq!(unique_name("Rock", &["Rock"]), "Rock (2)");
        assert_eq!(unique_name("Rock", &["Rock", "Rock (2)"]), "Rock (3)");
    }
}
