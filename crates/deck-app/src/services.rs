//! Raíz de composición: el único sitio que conoce las implementaciones
//! concretas. La interfaz recibe `Arc<dyn DriveService>`; cambiar el CLI por
//! otro motor solo toca este archivo.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use deck_cli::{CliInstaller, ProtonCli};
use deck_core::DriveService;

#[derive(Debug, Clone, Default)]
pub struct Services {
    pub installer: CliInstaller,
}

impl Services {
    /// Motor listo para usar si el CLI está instalado.
    pub fn connect(&self) -> Option<(Arc<dyn DriveService>, PathBuf)> {
        let binary = self.installer.find()?;
        Some((Self::engine(&binary), binary))
    }

    pub fn engine(binary: &Path) -> Arc<dyn DriveService> {
        Arc::new(ProtonCli::new(binary.to_path_buf()))
    }

    /// `~/.cache/drive-deck`.
    pub fn cache_dir() -> PathBuf {
        std::env::var_os("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))
            .unwrap_or_else(std::env::temp_dir)
            .join("drive-deck")
    }

    /// Copias para abrir archivos (se vacía al arrancar).
    pub fn open_cache_dir() -> PathBuf {
        Self::cache_dir().join("open")
    }

    /// Carpeta de descargas del usuario.
    pub fn downloads_dir() -> PathBuf {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_default();
        ["Descargas", "Downloads"]
            .iter()
            .map(|d| home.join(d))
            .find(|d| d.is_dir())
            .unwrap_or(home)
    }
}
