//! Casos de uso como valores (patrón Command): la interfaz construye una
//! [`Action`], la ejecuta contra cualquier [`DriveService`] y muestra el
//! [`Outcome`]. Añadir una operación = una variante + su rama aquí; la
//! interfaz no cambia su forma de ejecutarlas, notificarlas ni refrescar.

use std::path::PathBuf;

use crate::error::DriveResult;
use crate::path::{RemotePath, Section};
use crate::ports::DriveService;
use crate::sharing::{LinkSettings, Role};
use crate::transfer::{ConflictPolicy, TransferWatch};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    CreateFolder {
        parent: RemotePath,
        name: String,
    },
    Rename {
        path: RemotePath,
        new_name: String,
    },
    Move {
        items: Vec<RemotePath>,
        target: RemotePath,
    },
    Trash(Vec<RemotePath>),
    Restore(Vec<RemotePath>),
    DeleteForever(Vec<RemotePath>),
    EmptyTrash,
    Upload {
        files: Vec<PathBuf>,
        parent: RemotePath,
        policy: ConflictPolicy,
    },
    Download {
        items: Vec<RemotePath>,
        dir: PathBuf,
        policy: ConflictPolicy,
    },
    PublicLink(RemotePath),
    RemovePublicLink(RemotePath),
    Copy {
        items: Vec<RemotePath>,
        target: RemotePath,
    },
    /// Crea o reconfigura el enlace público y copia su dirección.
    SetLink {
        path: RemotePath,
        settings: LinkSettings,
    },
    Invite {
        path: RemotePath,
        emails: Vec<String>,
        role: Role,
        message: Option<String>,
    },
    RemoveMember {
        path: RemotePath,
        email: String,
    },
    AcceptInvitation(String),
    RejectInvitation(String),
    CreateAlbum(String),
    DeleteAlbum(RemotePath),
    AddToAlbum {
        album: RemotePath,
        photos: Vec<RemotePath>,
    },
}

/// Qué listados quedan desactualizados tras la acción.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refresh {
    Nothing,
    /// Solo estas carpetas.
    Folders(Vec<RemotePath>),
    /// Varias secciones (p. ej. papelera ↔ carpeta original): vaciar la caché.
    Everything,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    /// Frase para el usuario («Carpeta creada»).
    pub message: String,
    /// Texto que copiar al portapapeles (enlace público).
    pub clipboard: Option<String>,
    /// Hubo fallos parciales (transferencias).
    pub partial_failure: bool,
    pub refresh: Refresh,
    /// Acción que deshace esta (p. ej. restaurar lo enviado a la papelera).
    pub undo: Option<Box<Action>>,
}

impl Outcome {
    fn ok(message: impl Into<String>, refresh: Refresh) -> Self {
        Self {
            message: message.into(),
            clipboard: None,
            partial_failure: false,
            refresh,
            undo: None,
        }
    }

    fn with_undo(mut self, undo: Action) -> Self {
        self.undo = Some(Box::new(undo));
        self
    }
}

fn count(n: usize, one: &str, many: &str) -> String {
    if n == 1 {
        format!("1 {one}")
    } else {
        format!("{n} {many}")
    }
}

fn parents(items: &[RemotePath]) -> Vec<RemotePath> {
    let mut out: Vec<RemotePath> = items.iter().filter_map(RemotePath::parent).collect();
    out.dedup();
    out
}

impl Action {
    /// Texto mientras se ejecuta («Subiendo 3 archivos…»).
    pub fn progress_label(&self) -> String {
        match self {
            Self::CreateFolder { .. } => "Creando carpeta…".into(),
            Self::Rename { .. } => "Cambiando el nombre…".into(),
            Self::Move { items, .. } => {
                format!("Moviendo {}…", count(items.len(), "elemento", "elementos"))
            }
            Self::Trash(i) => format!(
                "Moviendo {} a la papelera…",
                count(i.len(), "elemento", "elementos")
            ),
            Self::Restore(i) => format!("Restaurando {}…", count(i.len(), "elemento", "elementos")),
            Self::DeleteForever(i) => {
                format!("Borrando {}…", count(i.len(), "elemento", "elementos"))
            }
            Self::EmptyTrash => "Vaciando la papelera…".into(),
            Self::Upload { files, .. } => {
                format!("Subiendo {}…", count(files.len(), "elemento", "elementos"))
            }
            Self::Download { items, .. } => format!(
                "Descargando {}…",
                count(items.len(), "elemento", "elementos")
            ),
            Self::PublicLink(_) => "Creando enlace…".into(),
            Self::RemovePublicLink(_) => "Quitando enlace…".into(),
            Self::Copy { items, .. } => {
                format!("Copiando {}…", count(items.len(), "elemento", "elementos"))
            }
            Self::SetLink { .. } => "Guardando el enlace…".into(),
            Self::Invite { emails, .. } => {
                format!(
                    "Invitando a {}…",
                    count(emails.len(), "persona", "personas")
                )
            }
            Self::RemoveMember { .. } => "Quitando el acceso…".into(),
            Self::AcceptInvitation(_) => "Aceptando la invitación…".into(),
            Self::RejectInvitation(_) => "Rechazando la invitación…".into(),
            Self::CreateAlbum(_) => "Creando el álbum…".into(),
            Self::DeleteAlbum(_) => "Borrando el álbum…".into(),
            Self::AddToAlbum { photos, .. } => {
                format!(
                    "Añadiendo {} al álbum…",
                    count(photos.len(), "foto", "fotos")
                )
            }
        }
    }

    /// Es una transferencia larga (se muestra en el panel de transferencias).
    pub fn is_transfer(&self) -> bool {
        matches!(self, Self::Upload { .. } | Self::Download { .. })
    }

    pub async fn execute(self, drive: &dyn DriveService) -> DriveResult<Outcome> {
        self.execute_watched(drive, &TransferWatch::default()).await
    }

    /// Como [`Self::execute`], informando del progreso de las transferencias.
    pub async fn execute_watched(
        self,
        drive: &dyn DriveService,
        watch: &TransferWatch,
    ) -> DriveResult<Outcome> {
        match self {
            Self::CreateFolder { parent, name } => {
                drive.create_folder(&parent, &name).await?;
                Ok(Outcome::ok(
                    format!("Carpeta «{}» creada", name.trim()),
                    Refresh::Folders(vec![parent]),
                ))
            }
            Self::Rename { path, new_name } => {
                drive.rename(&path, &new_name).await?;
                Ok(Outcome::ok(
                    "Nombre cambiado",
                    Refresh::Folders(parents(&[path])),
                ))
            }
            Self::Move { items, target } => {
                drive.move_to(&items, &target).await?;
                let mut folders = parents(&items);
                folders.push(target);
                Ok(Outcome::ok(
                    format!(
                        "{} movido{}",
                        count(items.len(), "elemento", "elementos"),
                        if items.len() == 1 { "" } else { "s" }
                    ),
                    Refresh::Folders(folders),
                ))
            }
            Self::Trash(items) => {
                drive.trash(&items).await?;
                // En la papelera quedan en su raíz con el mismo nombre.
                let trashed: Vec<RemotePath> = items
                    .iter()
                    .filter_map(|p| RemotePath::root(Section::Trash).child(p.name()?).ok())
                    .collect();
                let outcome = Outcome::ok(
                    format!(
                        "{} a la papelera",
                        count(items.len(), "elemento", "elementos")
                    ),
                    Refresh::Everything,
                );
                Ok(if trashed.len() == items.len() {
                    outcome.with_undo(Action::Restore(trashed))
                } else {
                    outcome
                })
            }
            Self::Restore(items) => {
                drive.restore(&items).await?;
                Ok(Outcome::ok(
                    format!(
                        "{} restaurado{}",
                        count(items.len(), "elemento", "elementos"),
                        if items.len() == 1 { "" } else { "s" }
                    ),
                    Refresh::Everything,
                ))
            }
            Self::DeleteForever(items) => {
                drive.delete_forever(&items).await?;
                Ok(Outcome::ok(
                    format!(
                        "{} borrado{} para siempre",
                        count(items.len(), "elemento", "elementos"),
                        if items.len() == 1 { "" } else { "s" }
                    ),
                    Refresh::Folders(parents(&items)),
                ))
            }
            Self::EmptyTrash => {
                drive.empty_trash().await?;
                Ok(Outcome::ok("Vaciando la papelera", Refresh::Everything))
            }
            Self::Upload {
                files,
                parent,
                policy,
            } => {
                let s = drive.upload(&files, &parent, policy, watch).await?;
                Ok(Outcome {
                    message: s.describe("subidos"),
                    clipboard: None,
                    partial_failure: !s.is_success(),
                    refresh: Refresh::Folders(vec![parent]),
                    undo: None,
                })
            }
            Self::Download { items, dir, policy } => {
                let s = drive.download(&items, &dir, policy, watch).await?;
                Ok(Outcome {
                    message: format!("{} en {}", s.describe("descargados"), dir.display()),
                    clipboard: None,
                    partial_failure: !s.is_success(),
                    refresh: Refresh::Nothing,
                    undo: None,
                })
            }
            Self::PublicLink(path) => {
                let url = drive.public_link(&path).await?;
                Ok(Outcome {
                    message: "Enlace copiado al portapapeles".into(),
                    clipboard: Some(url),
                    partial_failure: false,
                    refresh: Refresh::Folders(parents(&[path])),
                    undo: None,
                })
            }
            Self::RemovePublicLink(path) => {
                drive.remove_public_link(&path).await?;
                Ok(Outcome::ok(
                    "Enlace eliminado",
                    Refresh::Folders(parents(&[path])),
                ))
            }
            Self::Copy { items, target } => {
                drive.copy_to(&items, &target).await?;
                Ok(Outcome::ok(
                    format!(
                        "{} copiado{}",
                        count(items.len(), "elemento", "elementos"),
                        if items.len() == 1 { "" } else { "s" }
                    ),
                    Refresh::Folders(vec![target]),
                ))
            }
            Self::SetLink { path, settings } => {
                settings.validate()?;
                let link = drive.set_public_link(&path, &settings).await?;
                Ok(Outcome {
                    message: "Enlace guardado y copiado al portapapeles".into(),
                    clipboard: Some(link.url),
                    partial_failure: false,
                    refresh: Refresh::Folders(parents(&[path])),
                    undo: None,
                })
            }
            Self::Invite {
                path,
                emails,
                role,
                message,
            } => {
                if emails.is_empty() || emails.iter().any(|e| !crate::sharing::is_email(e)) {
                    return Err(crate::error::DriveError::Invalid(
                        "revisa los correos: alguno no es válido".into(),
                    ));
                }
                drive
                    .invite(&path, &emails, role, message.as_deref())
                    .await?;
                let mut folders = parents(&[path]);
                folders.push(RemotePath::root(Section::SharedByMe));
                Ok(Outcome::ok(
                    format!(
                        "Invitación enviada a {}",
                        count(emails.len(), "persona", "personas")
                    ),
                    Refresh::Folders(folders),
                ))
            }
            Self::RemoveMember { path, email } => {
                drive.remove_member(&path, &email).await?;
                let mut folders = parents(&[path]);
                folders.push(RemotePath::root(Section::SharedByMe));
                Ok(Outcome::ok(
                    format!("{email} ya no tiene acceso"),
                    Refresh::Folders(folders),
                ))
            }
            Self::AcceptInvitation(uid) => {
                drive.accept_invitation(&uid).await?;
                Ok(Outcome::ok("Invitación aceptada", Refresh::Everything))
            }
            Self::RejectInvitation(uid) => {
                drive.reject_invitation(&uid).await?;
                Ok(Outcome::ok("Invitación rechazada", Refresh::Nothing))
            }
            Self::CreateAlbum(name) => {
                crate::path::validate_name(&name)?;
                drive.create_album(name.trim()).await?;
                Ok(Outcome::ok(
                    format!("Álbum «{}» creado", name.trim()),
                    Refresh::Folders(vec![RemotePath::root(Section::Albums)]),
                ))
            }
            Self::DeleteAlbum(album) => {
                drive.delete_album(&album).await?;
                Ok(Outcome::ok(
                    "Álbum borrado (las fotos siguen en Fotos)",
                    Refresh::Folders(vec![RemotePath::root(Section::Albums)]),
                ))
            }
            Self::AddToAlbum { album, photos } => {
                drive.add_to_album(&album, &photos).await?;
                Ok(Outcome::ok(
                    format!(
                        "{} añadida{} al álbum",
                        count(photos.len(), "foto", "fotos"),
                        if photos.len() == 1 { "" } else { "s" }
                    ),
                    Refresh::Folders(vec![album, RemotePath::root(Section::Albums)]),
                ))
            }
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::path::Path;
    use std::sync::Mutex;

    use async_trait::async_trait;

    use super::*;
    use crate::error::DriveError;
    use crate::node::Node;
    use crate::path::Section;
    use crate::ports::{Albums, AuthService, Browser, Editor, Invitations, Sharing, Transfers};
    use crate::sharing::{Invitation, PublicLink, ShareStatus};
    use crate::transfer::TransferSummary;

    /// Motor falso: registra las llamadas.
    #[derive(Default)]
    pub(crate) struct FakeDrive {
        pub calls: Mutex<Vec<String>>,
    }

    impl FakeDrive {
        fn log(&self, s: impl Into<String>) {
            self.calls.lock().unwrap().push(s.into());
        }
    }

    #[async_trait]
    impl AuthService for FakeDrive {
        async fn is_signed_in(&self) -> DriveResult<bool> {
            Ok(true)
        }
        async fn sign_in(&self, _: Box<dyn FnOnce(String) + Send>) -> DriveResult<()> {
            Ok(())
        }
        async fn sign_out(&self) -> DriveResult<()> {
            Ok(())
        }
    }

    #[async_trait]
    impl Browser for FakeDrive {
        async fn list(&self, _: &RemotePath) -> DriveResult<Vec<Node>> {
            Ok(vec![])
        }
        async fn folder_size(&self, _: &RemotePath) -> DriveResult<u64> {
            Ok(0)
        }
    }

    #[async_trait]
    impl Editor for FakeDrive {
        async fn create_folder(&self, p: &RemotePath, n: &str) -> DriveResult<()> {
            self.log(format!("mkdir {} {n}", p.to_engine()));
            Ok(())
        }
        async fn rename(&self, _: &RemotePath, _: &str) -> DriveResult<()> {
            Ok(())
        }
        async fn move_to(&self, i: &[RemotePath], t: &RemotePath) -> DriveResult<()> {
            self.log(format!("mv {} -> {}", i.len(), t.to_engine()));
            Ok(())
        }
        async fn trash(&self, i: &[RemotePath]) -> DriveResult<()> {
            if i.iter().any(|p| p.name() == Some("bloqueado")) {
                return Err(DriveError::Engine("bloqueado".into()));
            }
            Ok(())
        }
        async fn restore(&self, _: &[RemotePath]) -> DriveResult<()> {
            Ok(())
        }
        async fn delete_forever(&self, _: &[RemotePath]) -> DriveResult<()> {
            Ok(())
        }
        async fn empty_trash(&self) -> DriveResult<()> {
            Ok(())
        }
        async fn copy_to(&self, i: &[RemotePath], t: &RemotePath) -> DriveResult<()> {
            self.log(format!("cp {} -> {}", i.len(), t.to_engine()));
            Ok(())
        }
    }

    #[async_trait]
    impl Transfers for FakeDrive {
        async fn upload(
            &self,
            f: &[PathBuf],
            _: &RemotePath,
            _: ConflictPolicy,
            w: &TransferWatch,
        ) -> DriveResult<TransferSummary> {
            w.report(1);
            Ok(TransferSummary {
                transferred_items: f.len() as u64,
                failed_items: 1,
                ..Default::default()
            })
        }
        async fn download(
            &self,
            _: &[RemotePath],
            _: &Path,
            _: ConflictPolicy,
            _: &TransferWatch,
        ) -> DriveResult<TransferSummary> {
            Ok(TransferSummary::default())
        }
    }

    #[async_trait]
    impl Sharing for FakeDrive {
        async fn share_status(&self, _: &RemotePath) -> DriveResult<ShareStatus> {
            Ok(ShareStatus::default())
        }
        async fn public_link(&self, _: &RemotePath) -> DriveResult<String> {
            Ok("https://drive.proton.me/urls/X".into())
        }
        async fn set_public_link(
            &self,
            _: &RemotePath,
            s: &LinkSettings,
        ) -> DriveResult<PublicLink> {
            self.log(format!("set-url {}", s.role.engine()));
            Ok(PublicLink {
                url: "https://drive.proton.me/urls/Y".into(),
                role: s.role,
                password: s.password.clone(),
                expires: s.expires.clone(),
                downloads: 0,
            })
        }
        async fn remove_public_link(&self, _: &RemotePath) -> DriveResult<()> {
            Ok(())
        }
        async fn invite(
            &self,
            _: &RemotePath,
            e: &[String],
            r: Role,
            _: Option<&str>,
        ) -> DriveResult<()> {
            self.log(format!("invite {} {}", e.len(), r.engine()));
            Ok(())
        }
        async fn remove_member(&self, _: &RemotePath, _: &str) -> DriveResult<()> {
            Ok(())
        }
    }

    #[async_trait]
    impl Invitations for FakeDrive {
        async fn invitations(&self) -> DriveResult<Vec<Invitation>> {
            Ok(vec![])
        }
        async fn accept_invitation(&self, _: &str) -> DriveResult<()> {
            Ok(())
        }
        async fn reject_invitation(&self, _: &str) -> DriveResult<()> {
            Ok(())
        }
    }

    #[async_trait]
    impl Albums for FakeDrive {
        async fn create_album(&self, n: &str) -> DriveResult<()> {
            self.log(format!("album {n}"));
            Ok(())
        }
        async fn delete_album(&self, _: &RemotePath) -> DriveResult<()> {
            Ok(())
        }
        async fn add_to_album(&self, _: &RemotePath, _: &[RemotePath]) -> DriveResult<()> {
            Ok(())
        }
    }

    #[tokio::test]
    async fn sharing_and_organizing() {
        let drive = FakeDrive::default();
        let file = root().child("a.txt").unwrap();
        let o = Action::SetLink {
            path: file.clone(),
            settings: LinkSettings {
                role: Role::Editor,
                password: Some(crate::sharing::Secret::new("larga-123")),
                expires: Some("2027-01-10".into()),
            },
        }
        .execute(&drive)
        .await
        .unwrap();
        assert_eq!(
            o.clipboard.as_deref(),
            Some("https://drive.proton.me/urls/Y")
        );
        // Validación antes de llegar al motor.
        let bad = Action::SetLink {
            path: file.clone(),
            settings: LinkSettings {
                password: Some(crate::sharing::Secret::new("corta")),
                ..Default::default()
            },
        }
        .execute(&drive)
        .await;
        assert!(matches!(bad, Err(DriveError::Invalid(_))));
        let bad = Action::Invite {
            path: file.clone(),
            emails: vec!["no-es-correo".into()],
            role: Role::Viewer,
            message: None,
        }
        .execute(&drive)
        .await;
        assert!(matches!(bad, Err(DriveError::Invalid(_))));
        let o = Action::Copy {
            items: vec![file],
            target: root().child("Docs").unwrap(),
        }
        .execute(&drive)
        .await
        .unwrap();
        assert_eq!(o.message, "1 elemento copiado");
        let o = Action::CreateAlbum(" Viaje ".into())
            .execute(&drive)
            .await
            .unwrap();
        assert_eq!(o.message, "Álbum «Viaje» creado");
        let calls = drive.calls.lock().unwrap().clone();
        assert_eq!(
            calls,
            vec!["set-url editor", "cp 1 -> /my-files/Docs", "album Viaje"]
        );
    }

    fn root() -> RemotePath {
        RemotePath::root(Section::MyFiles)
    }

    #[tokio::test]
    async fn executes_and_reports() {
        let drive = FakeDrive::default();
        let a = Action::CreateFolder {
            parent: root(),
            name: " Fotos ".into(),
        };
        let o = a.execute(&drive).await.unwrap();
        assert_eq!(o.message, "Carpeta «Fotos» creada");
        assert_eq!(o.refresh, Refresh::Folders(vec![root()]));

        let docs = root().child("Docs").unwrap();
        let item = root().child("a.txt").unwrap();
        let o = Action::Move {
            items: vec![item],
            target: docs.clone(),
        }
        .execute(&drive)
        .await
        .unwrap();
        assert_eq!(o.refresh, Refresh::Folders(vec![root(), docs]));
        assert_eq!(drive.calls.lock().unwrap().len(), 2);
    }

    #[tokio::test]
    async fn propagates_errors_and_partial_failures() {
        let drive = FakeDrive::default();
        let err = Action::Trash(vec![root().child("bloqueado").unwrap()])
            .execute(&drive)
            .await;
        assert_eq!(err, Err(DriveError::Engine("bloqueado".into())));
        let o = Action::Trash(vec![root().child("Docs").unwrap().child("a.txt").unwrap()])
            .execute(&drive)
            .await
            .unwrap();
        assert_eq!(
            o.undo.as_deref(),
            Some(&Action::Restore(vec![
                RemotePath::root(Section::Trash).child("a.txt").unwrap()
            ]))
        );

        let up = Action::Upload {
            files: vec!["a".into(), "b".into()],
            parent: root(),
            policy: ConflictPolicy::Skip,
        };
        assert_eq!(up.progress_label(), "Subiendo 2 elementos…");
        assert!(up.is_transfer());
        let o = up.execute(&drive).await.unwrap();
        assert!(o.partial_failure);
        assert_eq!(o.message, "2 subidos · 1 con error");

        let o = Action::PublicLink(root().child("a").unwrap())
            .execute(&drive)
            .await
            .unwrap();
        assert_eq!(
            o.clipboard.as_deref(),
            Some("https://drive.proton.me/urls/X")
        );
    }
}
