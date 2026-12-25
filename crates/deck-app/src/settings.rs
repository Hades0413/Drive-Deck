//! Preferencias del usuario, en `~/.config/drive-deck/settings.json`.
//! Campos con valor por defecto: un archivo antiguo o incompleto sigue valiendo.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Miniaturas de imágenes en la lista (descarga cada imagen una vez).
    pub thumbnails: bool,
    /// Al cerrar la ventana con transferencias en curso, terminarlas antes de salir.
    pub finish_in_background: bool,
    /// Avisos del sistema al terminar transferencias con la ventana sin foco.
    pub notifications: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            thumbnails: true,
            finish_in_background: true,
            notifications: true,
        }
    }
}

impl Settings {
    fn file() -> PathBuf {
        crate::fsutil::config_dir().join("settings.json")
    }

    pub fn load() -> Self {
        std::fs::read(Self::file())
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) {
        let result = serde_json::to_vec_pretty(self)
            .map_err(std::io::Error::other)
            .and_then(|bytes| crate::fsutil::write_private_atomic(&Self::file(), &bytes));
        if let Err(e) = result {
            tracing::warn!("no se pudieron guardar las preferencias: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_fields_take_defaults() {
        let s: Settings = serde_json::from_str(r#"{"thumbnails":false}"#).unwrap();
        assert!(!s.thumbnails);
        assert!(s.finish_in_background && s.notifications);
    }
}
