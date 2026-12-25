//! Un elemento remoto (archivo, carpeta, foto o álbum).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum NodeKind {
    File,
    Folder,
    Photo,
    Album,
}

impl NodeKind {
    /// Se puede entrar en él como en una carpeta.
    pub fn is_container(self) -> bool {
        matches!(self, Self::Folder | Self::Album)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Node {
    /// Identificador estable (`volumen~nodo`): sirve de ruta si el nombre no se puede descifrar.
    pub uid: String,
    pub parent_uid: Option<String>,
    /// `None` si el nombre no se pudo descifrar.
    pub name: Option<String>,
    pub kind: NodeKind,
    pub media_type: Option<String>,
    /// Tamaño actual en bytes (solo archivos).
    pub size: Option<u64>,
    /// Fecha de modificación declarada (ISO 8601, UTC).
    pub modified: Option<String>,
    /// Fecha de creación en Proton Drive (ISO 8601, UTC).
    pub created: Option<String>,
    pub shared: bool,
    pub shared_by_link: bool,
    /// Fecha en que se movió a la papelera (ISO 8601), si está en ella.
    pub trashed: Option<String>,
}

impl Node {
    /// Nombre para mostrar; si no se pudo descifrar, un texto que lo indica.
    pub fn display_name(&self) -> &str {
        self.name.as_deref().unwrap_or("(nombre no disponible)")
    }

    /// Segmento con el que se direcciona en una ruta: el nombre, o el UID si no hay nombre.
    pub fn path_segment(&self) -> &str {
        self.name.as_deref().unwrap_or(&self.uid)
    }

    /// Extensión en minúsculas (`"pdf"`), útil para iconos y filtros.
    pub fn extension(&self) -> Option<String> {
        let name = self.name.as_deref()?;
        let (stem, ext) = name.rsplit_once('.')?;
        (!stem.is_empty() && !ext.is_empty()).then(|| ext.to_lowercase())
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn node(name: &str, kind: NodeKind) -> Node {
        Node {
            uid: format!("vol~{name}"),
            parent_uid: None,
            name: Some(name.to_owned()),
            kind,
            media_type: None,
            size: None,
            modified: None,
            created: None,
            shared: false,
            shared_by_link: false,
            trashed: None,
        }
    }

    #[test]
    fn extension_and_fallbacks() {
        assert_eq!(
            node("Informe.PDF", NodeKind::File).extension().as_deref(),
            Some("pdf")
        );
        assert_eq!(node(".bashrc", NodeKind::File).extension(), None);
        assert_eq!(node("sin-extension", NodeKind::File).extension(), None);
        let mut hidden = node("x", NodeKind::File);
        hidden.name = None;
        assert_eq!(hidden.path_segment(), "vol~x");
        assert_eq!(hidden.display_name(), "(nombre no disponible)");
    }
}
