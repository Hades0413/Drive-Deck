//! Últimas carpetas vistas, guardadas en disco: al abrir la app se muestran al
//! instante mientras la sesión arranca y se refrescan por detrás.
//!
//! Solo nombres, tamaños y fechas (lo que ya enseña la lista), en un archivo
//! privado (0600) dentro de la caché del usuario. Se borra al cerrar sesión.
//! Se escribe de forma atómica ([`crate::fsutil`]): un corte a medias nunca
//! deja un archivo roto.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use deck_core::{Node, RemotePath};
use serde::{Deserialize, Serialize};

/// Cambia si cambia el formato: un archivo de otra versión se ignora.
const FORMAT: u32 = 1;

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Snapshot {
    format: u32,
    pub folders: Vec<(RemotePath, Vec<Node>)>,
}

impl Snapshot {
    pub fn new(folders: Vec<(RemotePath, Arc<[Node]>)>) -> Self {
        Self {
            format: FORMAT,
            folders: folders.into_iter().map(|(p, n)| (p, n.to_vec())).collect(),
        }
    }

    pub fn into_entries(self) -> impl Iterator<Item = (RemotePath, Arc<[Node]>)> {
        self.folders.into_iter().map(|(p, n)| (p, n.into()))
    }
}

#[derive(Debug, Clone)]
pub struct ListingStore {
    file: PathBuf,
}

impl ListingStore {
    pub fn new(dir: &Path) -> Self {
        Self {
            file: dir.join("listings.json"),
        }
    }

    pub fn default_location() -> Self {
        Self::new(&crate::services::Services::cache_dir())
    }

    /// Lo guardado, o nada si no existe, es de otra versión o está dañado.
    pub fn load(&self) -> Option<Snapshot> {
        let data = std::fs::read(&self.file).ok()?;
        let snap: Snapshot = serde_json::from_slice(&data)
            .inspect_err(|e| tracing::info!("caché de carpetas ignorada: {e}"))
            .ok()?;
        (snap.format == FORMAT).then_some(snap)
    }

    pub fn save(&self, snapshot: &Snapshot) -> std::io::Result<()> {
        let bytes = serde_json::to_vec(snapshot).map_err(std::io::Error::other)?;
        crate::fsutil::write_private_atomic(&self.file, &bytes)
    }

    pub fn clear(&self) {
        let _ = std::fs::remove_file(&self.file);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use deck_core::{NodeKind, Section};
    use std::os::unix::fs::PermissionsExt;

    fn node(name: &str) -> Node {
        Node {
            uid: format!("v~{name}"),
            parent_uid: None,
            name: Some(name.into()),
            kind: NodeKind::File,
            media_type: None,
            size: Some(3),
            modified: None,
            created: None,
            shared: false,
            shared_by_link: false,
            trashed: None,
        }
    }

    #[test]
    fn round_trip_private_and_tolerant() {
        let dir = std::env::temp_dir().join(format!("deck-store-{}", std::process::id()));
        let store = ListingStore::new(&dir);
        assert!(store.load().is_none());
        let root = RemotePath::root(Section::MyFiles);
        let nodes: Arc<[Node]> = vec![node("a"), node("b")].into();
        store
            .save(&Snapshot::new(vec![(root.clone(), nodes)]))
            .unwrap();
        let mode = std::fs::metadata(dir.join("listings.json"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
        let back: Vec<_> = store.load().unwrap().into_entries().collect();
        assert_eq!(back.len(), 1);
        assert_eq!(back[0].0, root);
        assert_eq!(back[0].1.len(), 2);
        // Archivo dañado o de otra versión: se ignora sin fallar.
        std::fs::write(dir.join("listings.json"), b"{roto").unwrap();
        assert!(store.load().is_none());
        std::fs::write(dir.join("listings.json"), br#"{"format":99,"folders":[]}"#).unwrap();
        assert!(store.load().is_none());
        store.clear();
        assert!(!dir.join("listings.json").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
