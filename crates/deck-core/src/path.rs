//! Rutas remotas: una sección raíz (Mis archivos, Papelera…) más segmentos.

use serde::{Deserialize, Serialize};

use crate::error::{DriveError, DriveResult};

/// Secciones raíz de Proton Drive que muestra la app.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Section {
    MyFiles,
    Devices,
    Photos,
    Albums,
    SharedByMe,
    SharedWithMe,
    Trash,
}

impl Section {
    pub const ALL: [Section; 7] = [
        Self::MyFiles,
        Self::Devices,
        Self::Photos,
        Self::Albums,
        Self::SharedByMe,
        Self::SharedWithMe,
        Self::Trash,
    ];

    /// Raíz tal como la entiende el motor.
    pub fn root(self) -> &'static str {
        match self {
            Self::MyFiles => "/my-files",
            Self::Devices => "/devices",
            Self::SharedByMe => "/shared-by-me",
            Self::SharedWithMe => "/shared-with-me",
            Self::Photos => "/photos",
            Self::Albums => "/albums",
            Self::Trash => "/trash",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::MyFiles => "Mis archivos",
            Self::Devices => "Dispositivos",
            Self::SharedByMe => "Compartido",
            Self::SharedWithMe => "Compartido conmigo",
            Self::Photos => "Fotos",
            Self::Albums => "Álbumes",
            Self::Trash => "Papelera",
        }
    }

    /// Nombre de icono simbólico del tema (freedesktop / Adwaita).
    pub fn icon(self) -> &'static str {
        match self {
            Self::MyFiles => "folder-symbolic",
            Self::Devices => "computer-symbolic",
            Self::SharedByMe => "emblem-shared-symbolic",
            Self::SharedWithMe => "system-users-symbolic",
            Self::Photos => "image-x-generic-symbolic",
            Self::Albums => "view-grid-symbolic",
            Self::Trash => "user-trash-symbolic",
        }
    }

    /// Se pueden subir archivos y crear carpetas (el motor solo lo permite aquí).
    pub fn accepts_uploads(self) -> bool {
        matches!(self, Self::MyFiles | Self::Devices | Self::SharedWithMe)
    }

    pub fn is_trash(self) -> bool {
        matches!(self, Self::Trash)
    }

    /// Lo de aquí se puede copiar a otra carpeta.
    pub fn allows_copy_from(self) -> bool {
        !matches!(self, Self::Trash | Self::Albums)
    }
}

/// Ruta dentro de una sección. Inmutable: cada navegación crea una nueva.
/// Al leerla de disco se valida igual que al construirla.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "RawPath")]
pub struct RemotePath {
    section: Section,
    segments: Vec<String>,
}

#[derive(Deserialize)]
struct RawPath {
    section: Section,
    segments: Vec<String>,
}

impl TryFrom<RawPath> for RemotePath {
    type Error = DriveError;

    fn try_from(raw: RawPath) -> DriveResult<Self> {
        raw.segments
            .iter()
            .try_fold(Self::root(raw.section), |path, s| path.child(s))
    }
}

impl RemotePath {
    pub fn root(section: Section) -> Self {
        Self {
            section,
            segments: Vec::new(),
        }
    }

    pub fn section(&self) -> Section {
        self.section
    }

    pub fn segments(&self) -> &[String] {
        &self.segments
    }

    pub fn is_root(&self) -> bool {
        self.segments.is_empty()
    }

    /// Ruta hija. Rechaza nombres vacíos o con caracteres de control.
    pub fn child(&self, name: &str) -> DriveResult<Self> {
        validate_name(name)?;
        let mut segments = self.segments.clone();
        segments.push(name.to_owned());
        Ok(Self {
            section: self.section,
            segments,
        })
    }

    pub fn parent(&self) -> Option<Self> {
        let (_, rest) = self.segments.split_last()?;
        Some(Self {
            section: self.section,
            segments: rest.to_vec(),
        })
    }

    /// Las `depth` primeras partes (0 = raíz): para saltar desde las migas de pan.
    pub fn truncated(&self, depth: usize) -> Self {
        Self {
            section: self.section,
            segments: self.segments[..depth.min(self.segments.len())].to_vec(),
        }
    }

    /// Último segmento (nombre del elemento al que apunta).
    pub fn name(&self) -> Option<&str> {
        self.segments.last().map(String::as_str)
    }

    /// Forma que entiende el motor: `/` dentro de un nombre se escapa como `\/`.
    pub fn to_engine(&self) -> String {
        let mut out = self.section.root().to_owned();
        for s in &self.segments {
            out.push('/');
            out.push_str(&s.replace('\\', "\\\\").replace('/', "\\/"));
        }
        out
    }

    /// Texto para mostrar: `Mis archivos › Trabajo › 2026`.
    pub fn breadcrumbs(&self) -> Vec<&str> {
        std::iter::once(self.section.label())
            .chain(self.segments.iter().map(String::as_str))
            .collect()
    }
}

/// Nombre válido para un archivo o carpeta remota.
pub fn validate_name(name: &str) -> DriveResult<()> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err(DriveError::Invalid("el nombre no puede estar vacío".into()));
    }
    if trimmed == "." || trimmed == ".." {
        return Err(DriveError::Invalid("nombre no válido".into()));
    }
    if name.chars().any(char::is_control) {
        return Err(DriveError::Invalid(
            "el nombre no puede tener caracteres de control".into(),
        ));
    }
    if name.len() > 255 {
        return Err(DriveError::Invalid("el nombre es demasiado largo".into()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn engine_paths_escape_slashes() {
        let p = RemotePath::root(Section::MyFiles)
            .child("Trabajo")
            .unwrap()
            .child("a/b")
            .unwrap();
        assert_eq!(p.to_engine(), r"/my-files/Trabajo/a\/b");
        assert_eq!(RemotePath::root(Section::Trash).to_engine(), "/trash");
    }

    #[test]
    fn navigation() {
        let p = RemotePath::root(Section::MyFiles)
            .child("A")
            .unwrap()
            .child("B")
            .unwrap();
        assert_eq!(p.name(), Some("B"));
        assert_eq!(p.parent().unwrap().to_engine(), "/my-files/A");
        assert_eq!(p.truncated(0), RemotePath::root(Section::MyFiles));
        assert_eq!(p.breadcrumbs(), vec!["Mis archivos", "A", "B"]);
        assert!(RemotePath::root(Section::Photos).parent().is_none());
    }

    #[test]
    fn rejects_bad_names() {
        let root = RemotePath::root(Section::MyFiles);
        for bad in ["", "   ", ".", "..", "a\nb"] {
            assert!(root.child(bad).is_err(), "{bad:?}");
        }
        assert!(root.child(&"x".repeat(256)).is_err());
    }

    #[test]
    fn section_capabilities() {
        assert!(Section::MyFiles.accepts_uploads());
        assert!(!Section::Trash.accepts_uploads());
        assert_eq!(Section::ALL.len(), 7);
        assert!(!Section::SharedByMe.accepts_uploads());
        assert!(!Section::Albums.accepts_uploads());
        assert!(!Section::Albums.allows_copy_from());
        assert_eq!(RemotePath::root(Section::Albums).to_engine(), "/albums");
    }

    #[test]
    fn deserializing_validates() {
        let ok = RemotePath::root(Section::MyFiles).child("a").unwrap();
        let json = serde_json::to_string(&ok).unwrap();
        assert_eq!(serde_json::from_str::<RemotePath>(&json).unwrap(), ok);
        let bad = r#"{"section":"MyFiles","segments":["a\u0000b"]}"#;
        assert!(serde_json::from_str::<RemotePath>(bad).is_err());
    }
}
