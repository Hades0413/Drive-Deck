//! [`ProtonCli`]: los puertos de `deck-core` implementados con el CLI oficial.
//!
//! Tres vías, cada una con su cola:
//! - **sesión** ([`Shell`]): un CLI interactivo que se mantiene abierto para las
//!   operaciones rápidas (listar, renombrar, mover, enlaces, abrir). Evita los
//!   ~3 s de arranque por operación; se cierra solo tras 2 min sin uso.
//! - **transferencias** ([`Runner`]): un proceso por subida o descarga (hasta
//!   [`PARALLEL_TRANSFERS`] a la vez), con progreso leído del kernel y
//!   reintentos si se corta la red. Lo largo nunca bloquea la navegación.
//! - **cuenta** ([`Runner`]): iniciar y cerrar sesión.
//!
//! Si la sesión no puede arrancar, las operaciones rápidas usan un proceso
//! aparte como antes: más lento, pero funciona igual.

use std::path::{Path, PathBuf};

use async_trait::async_trait;
use std::time::Duration;

use deck_core::transfer::{is_transient, retry_is_safe};
use deck_core::{
    Albums, AuthService, Browser, ConflictPolicy, DriveError, DriveResult, Editor, Invitation,
    Invitations, LinkSettings, Node, PublicLink, RemotePath, Role, Section, ShareStatus, Sharing,
    TransferSummary, TransferWatch, Transfers, path::validate_name,
};
use serde::Deserialize;
use serde::de::DeserializeOwned;

use crate::args;
use crate::json::{self, CliBatchItem, CliNode, CliTransfer};
use crate::runner::{Runner, classify, timeouts};
use crate::session::Shell;

/// Transferencias simultáneas: aprovecha la conexión sin saturar el equipo.
pub const PARALLEL_TRANSFERS: usize = 2;
/// Esperas antes de cada reintento tras un corte de red.
const RETRY_DELAYS: [Duration; 2] = [Duration::from_secs(5), Duration::from_secs(20)];

#[derive(Debug, Clone)]
pub struct ProtonCli {
    shell: Shell,
    fallback: Runner,
    transfers: Runner,
    account: Runner,
}

impl ProtonCli {
    pub fn new(binary: PathBuf) -> Self {
        Self {
            shell: Shell::new(binary.clone()),
            fallback: Runner::new(binary.clone()),
            transfers: Runner::with_parallel(binary.clone(), PARALLEL_TRANSFERS),
            account: Runner::new(binary),
        }
    }

    /// Respuesta del shell: sin código de salida, error = nada en stdout y un
    /// mensaje en stderr.
    async fn interpret(&self, reply: crate::session::Reply) -> DriveResult<String> {
        if reply.stdout.is_empty() && !reply.stderr.trim().is_empty() {
            let err = classify(&reply.stderr);
            if err == DriveError::AuthRequired {
                self.shell.reset().await;
            }
            Err(err)
        } else {
            Ok(reply.stdout)
        }
    }

    /// Órdenes con datos sensibles (contraseña de un enlace): solo por la
    /// entrada del shell; si no está disponible, se falla en vez de usar un
    /// proceso suelto.
    async fn quick_private(&self, args: Vec<String>) -> DriveResult<String> {
        match self.shell.run(&args, timeouts::QUICK).await {
            Ok(reply) => self.interpret(reply).await,
            Err(e @ (DriveError::EngineMissing | DriveError::AuthRequired)) => Err(e),
            Err(e) => Err(DriveError::Engine(format!(
                "no se pudo usar la sesión segura del CLI ({e}); inténtalo de nuevo"
            ))),
        }
    }

    /// Operación rápida: devuelve stdout si fue bien.
    async fn quick(&self, args: Vec<String>) -> DriveResult<String> {
        if args::is_sensitive(&args) {
            return self.quick_private(args).await;
        }
        match self.shell.run(&args, timeouts::QUICK).await {
            Ok(reply) => self.interpret(reply).await,
            Err(DriveError::EngineMissing) => Err(DriveError::EngineMissing),
            // La sesión no arranca: proceso aparte, como antes.
            Err(e @ (DriveError::Io(_) | DriveError::Engine(_))) => {
                tracing::info!("sesión no disponible ({e}); uso un proceso aparte");
                Ok(self.fallback.run_ok(&args, timeouts::QUICK).await?.stdout)
            }
            Err(e) => Err(e),
        }
    }

    async fn quick_json<T: DeserializeOwned>(&self, args: Vec<String>) -> DriveResult<T> {
        let out = self.quick(args).await?;
        serde_json::from_str(out.trim())
            .map_err(|e| DriveError::Engine(format!("respuesta inesperada del CLI: {e}")))
    }

    /// Operación por lotes: los fallos parciales se convierten en error (el CLI
    /// los da por buenos).
    async fn batch(&self, args: Vec<String>) -> DriveResult<()> {
        let out = self.quick(args).await?;
        let text = out.trim();
        if text.is_empty() {
            return Ok(());
        }
        match serde_json::from_str::<Vec<CliBatchItem>>(text) {
            Ok(items) => json::batch_errors(&items).map_or(Ok(()), |m| Err(DriveError::Engine(m))),
            Err(_) => Ok(()),
        }
    }

    /// Transferencia con reintentos si se corta la red (solo cuando repetirla
    /// no puede duplicar nada).
    async fn transfer(
        &self,
        args: Vec<String>,
        policy: ConflictPolicy,
        watch: &TransferWatch,
    ) -> DriveResult<TransferSummary> {
        let mut delays = RETRY_DELAYS.iter();
        loop {
            match self.transfer_once(&args, watch).await {
                Err(e) if is_transient(&e) && retry_is_safe(policy) => match delays.next() {
                    Some(delay) => {
                        tracing::warn!("transferencia interrumpida ({e}); reintento en {delay:?}");
                        tokio::time::sleep(*delay).await;
                    }
                    None => return Err(e),
                },
                result => return result,
            }
        }
    }

    async fn transfer_once(
        &self,
        args: &[String],
        watch: &TransferWatch,
    ) -> DriveResult<TransferSummary> {
        // Sale con 1 si falla algún elemento, pero imprime el resumen igualmente.
        let out = self
            .transfers
            .run_watched(args, timeouts::TRANSFER, watch)
            .await?;
        match serde_json::from_str::<CliTransfer>(out.stdout.trim()) {
            Ok(summary) => Ok(summary.into()),
            Err(_) if !out.success => Err(classify(&out.stderr)),
            Err(e) => Err(DriveError::Engine(format!("resumen ilegible: {e}"))),
        }
    }
}

fn non_empty(items: &[RemotePath]) -> DriveResult<()> {
    if items.is_empty() {
        Err(DriveError::Invalid("no hay elementos seleccionados".into()))
    } else {
        Ok(())
    }
}

#[async_trait]
impl AuthService for ProtonCli {
    async fn is_signed_in(&self) -> DriveResult<bool> {
        // De paso arranca la sesión: la primera carpeta ya sale rápida.
        let root = RemotePath::root(deck_core::Section::MyFiles);
        match self.quick(args::info(&root)).await {
            Ok(_) => Ok(true),
            Err(DriveError::AuthRequired) => Ok(false),
            Err(e) => Err(e),
        }
    }

    async fn sign_in(&self, on_url: Box<dyn FnOnce(String) + Send>) -> DriveResult<()> {
        self.shell.reset().await;
        let mut on_url = Some(on_url);
        self.account
            .run_streaming(&args::sign_in(), timeouts::SIGN_IN, |line| {
                if let Some(url) = json::sign_in_url(line)
                    && let Some(f) = on_url.take()
                {
                    f(url);
                }
            })
            .await
    }

    async fn sign_out(&self) -> DriveResult<()> {
        self.shell.reset().await;
        self.account
            .run_ok(&args::sign_out(), timeouts::QUICK)
            .await
            .map(drop)
    }
}

#[async_trait]
impl Browser for ProtonCli {
    async fn list(&self, path: &RemotePath) -> DriveResult<Vec<Node>> {
        // Los álbumes tienen sus propias órdenes (`filesystem list /albums` no vale).
        let args = match (path.section(), path.segments().len()) {
            (Section::Albums, 0) => args::albums(),
            (Section::Albums, 1) => args::album_photos(path),
            (Section::Albums, _) => {
                return Err(DriveError::NotFound(path.to_engine()));
            }
            _ => args::list(path),
        };
        let nodes: Vec<CliNode> = self.quick_json(args).await?;
        Ok(nodes.into_iter().map(Node::from).collect())
    }

    async fn folder_size(&self, path: &RemotePath) -> DriveResult<u64> {
        #[derive(Deserialize)]
        struct Size {
            size: u64,
        }
        Ok(self.quick_json::<Size>(args::size(path)).await?.size)
    }
}

#[async_trait]
impl Editor for ProtonCli {
    async fn create_folder(&self, parent: &RemotePath, name: &str) -> DriveResult<()> {
        validate_name(name)?;
        if !parent.section().accepts_uploads() {
            return Err(DriveError::Invalid(
                "aquí no se pueden crear carpetas".into(),
            ));
        }
        self.quick(args::create_folder(parent, name.trim()))
            .await
            .map(drop)
    }

    async fn rename(&self, path: &RemotePath, new_name: &str) -> DriveResult<()> {
        validate_name(new_name)?;
        self.quick(args::rename(path, new_name.trim()))
            .await
            .map(drop)
    }

    async fn move_to(&self, items: &[RemotePath], target: &RemotePath) -> DriveResult<()> {
        non_empty(items)?;
        self.batch(args::move_to(items, target)).await
    }

    async fn trash(&self, items: &[RemotePath]) -> DriveResult<()> {
        non_empty(items)?;
        self.batch(args::trash(items)).await
    }

    async fn restore(&self, items: &[RemotePath]) -> DriveResult<()> {
        non_empty(items)?;
        self.batch(args::restore(items)).await
    }

    async fn delete_forever(&self, items: &[RemotePath]) -> DriveResult<()> {
        non_empty(items)?;
        if items.iter().any(|p| !p.section().is_trash()) {
            return Err(DriveError::Invalid(
                "solo se borra para siempre lo que está en la papelera".into(),
            ));
        }
        self.batch(args::delete(items)).await
    }

    async fn empty_trash(&self) -> DriveResult<()> {
        self.quick(args::empty_trash()).await.map(drop)
    }

    async fn copy_to(&self, items: &[RemotePath], target: &RemotePath) -> DriveResult<()> {
        non_empty(items)?;
        self.batch(args::copy(items, target)).await
    }
}

#[async_trait]
impl Transfers for ProtonCli {
    async fn upload(
        &self,
        local: &[PathBuf],
        parent: &RemotePath,
        policy: ConflictPolicy,
        watch: &TransferWatch,
    ) -> DriveResult<TransferSummary> {
        if local.is_empty() {
            return Err(DriveError::Invalid("no hay archivos que subir".into()));
        }
        if !parent.section().accepts_uploads() {
            return Err(DriveError::Invalid("aquí no se puede subir".into()));
        }
        // El CLI expande comodines: rutas que no existen se rechazan antes.
        if let Some(missing) = local.iter().find(|p| !p.exists()) {
            return Err(DriveError::NotFound(missing.display().to_string()));
        }
        self.transfer(args::upload(local, parent, policy), policy, watch)
            .await
    }

    async fn download(
        &self,
        items: &[RemotePath],
        local_dir: &Path,
        policy: ConflictPolicy,
        watch: &TransferWatch,
    ) -> DriveResult<TransferSummary> {
        non_empty(items)?;
        self.transfer(args::download(items, local_dir, policy), policy, watch)
            .await
    }

    /// Por la sesión abierta: abrir un archivo deja de pagar el arranque.
    async fn fetch(&self, item: &RemotePath, local_dir: &Path) -> DriveResult<TransferSummary> {
        let args = args::download(
            std::slice::from_ref(item),
            local_dir,
            ConflictPolicy::Replace,
        );
        let out = self.quick(args).await?;
        serde_json::from_str::<CliTransfer>(out.trim())
            .map(Into::into)
            .map_err(|e| DriveError::Engine(format!("resumen ilegible: {e}")))
    }
}

#[async_trait]
impl Sharing for ProtonCli {
    async fn share_status(&self, path: &RemotePath) -> DriveResult<ShareStatus> {
        let out = self.quick(args::share_status(path)).await?;
        // Sin compartir, el CLI imprime `undefined` en vez de JSON.
        match out.trim() {
            "" | "undefined" | "null" => Ok(ShareStatus::default()),
            text => serde_json::from_str::<serde_json::Value>(text)
                .map(|v| json::share_status(&v))
                .map_err(|e| DriveError::Engine(format!("respuesta inesperada del CLI: {e}"))),
        }
    }

    async fn public_link(&self, path: &RemotePath) -> DriveResult<String> {
        // `set-url` sustituye la configuración: si ya hay enlace (quizá con
        // contraseña o caducidad puestas en la web), se lee sin tocarlo.
        if let Some(link) = self.share_status(path).await?.link {
            return Ok(link.url);
        }
        let v: serde_json::Value = self.quick_json(args::set_public_link(path)).await?;
        json::find_public_url(&v)
            .ok_or_else(|| DriveError::Engine("el CLI no devolvió el enlace".into()))
    }

    async fn set_public_link(
        &self,
        path: &RemotePath,
        settings: &LinkSettings,
    ) -> DriveResult<PublicLink> {
        settings.validate()?;
        let out = self.quick(args::set_url(path, settings)).await?;
        let v: serde_json::Value = serde_json::from_str(out.trim())
            .map_err(|e| DriveError::Engine(format!("respuesta inesperada del CLI: {e}")))?;
        json::share_status(&v)
            .link
            .ok_or_else(|| DriveError::Engine("el CLI no devolvió el enlace".into()))
    }

    async fn remove_public_link(&self, path: &RemotePath) -> DriveResult<()> {
        self.quick(args::remove_public_link(path)).await.map(drop)
    }

    async fn invite(
        &self,
        path: &RemotePath,
        emails: &[String],
        role: Role,
        message: Option<&str>,
    ) -> DriveResult<()> {
        if emails.is_empty() || emails.iter().any(|e| !deck_core::sharing::is_email(e)) {
            return Err(DriveError::Invalid("revisa los correos".into()));
        }
        self.quick(args::invite(path, emails, role, message))
            .await
            .map(drop)
    }

    async fn remove_member(&self, path: &RemotePath, email: &str) -> DriveResult<()> {
        self.quick(args::remove_member(path, email)).await.map(drop)
    }
}

#[async_trait]
impl Invitations for ProtonCli {
    async fn invitations(&self) -> DriveResult<Vec<Invitation>> {
        let v: serde_json::Value = self.quick_json(args::invitations()).await?;
        Ok(json::invitations(&v))
    }

    async fn accept_invitation(&self, uid: &str) -> DriveResult<()> {
        self.quick(args::accept_invitation(uid)).await.map(drop)
    }

    async fn reject_invitation(&self, uid: &str) -> DriveResult<()> {
        self.quick(args::reject_invitation(uid)).await.map(drop)
    }
}

#[async_trait]
impl Albums for ProtonCli {
    async fn create_album(&self, name: &str) -> DriveResult<()> {
        validate_name(name)?;
        self.quick(args::create_album(name.trim())).await.map(drop)
    }

    async fn delete_album(&self, album: &RemotePath) -> DriveResult<()> {
        if album.section() != Section::Albums || album.segments().len() != 1 {
            return Err(DriveError::Invalid("eso no es un álbum".into()));
        }
        self.quick(args::delete_album(album)).await.map(drop)
    }

    async fn add_to_album(&self, album: &RemotePath, photos: &[RemotePath]) -> DriveResult<()> {
        non_empty(photos)?;
        self.quick(args::add_to_album(album, photos))
            .await
            .map(drop)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use deck_core::Section;

    #[tokio::test]
    async fn validates_before_calling_the_cli() {
        // Binario inexistente: si llegara a ejecutarse daría EngineMissing.
        let cli = ProtonCli::new("/nonexistent/proton-drive".into());
        let root = RemotePath::root(Section::MyFiles);
        let trash = RemotePath::root(Section::Trash);
        assert!(matches!(
            cli.create_folder(&root, "  ").await,
            Err(DriveError::Invalid(_))
        ));
        assert!(matches!(
            cli.create_folder(&trash, "x").await,
            Err(DriveError::Invalid(_))
        ));
        assert!(matches!(cli.trash(&[]).await, Err(DriveError::Invalid(_))));
        let file = root.child("a.txt").unwrap();
        assert!(matches!(
            cli.delete_forever(&[file]).await,
            Err(DriveError::Invalid(_))
        ));
        assert!(matches!(
            cli.upload(
                &[PathBuf::from("/no/existe.txt")],
                &root,
                ConflictPolicy::Skip,
                &TransferWatch::default()
            )
            .await,
            Err(DriveError::NotFound(_))
        ));
        assert_eq!(cli.list(&root).await, Err(DriveError::EngineMissing));
    }

    /// Con la sesión real de esta máquina: solo lectura.
    #[tokio::test]
    #[ignore = "usa la cuenta de Proton Drive del equipo"]
    async fn real_session_is_fast_after_warmup() {
        let bin = crate::CliInstaller::default()
            .find()
            .expect("CLI instalado");
        let cli = ProtonCli::new(bin);
        let t = std::time::Instant::now();
        assert!(cli.is_signed_in().await.unwrap());
        let warmup = t.elapsed();
        let root = RemotePath::root(Section::MyFiles);
        let t = std::time::Instant::now();
        let first = cli.list(&root).await.unwrap();
        let second = cli.list(&root).await.unwrap();
        let size = cli.folder_size(&root).await.unwrap();
        let elapsed = t.elapsed();
        eprintln!(
            "arranque {warmup:?}; 2 listados + tamaño: {elapsed:?} ({} elementos, {size} bytes)",
            first.len()
        );
        assert_eq!(first.len(), second.len());
        assert!(elapsed < std::time::Duration::from_secs(4), "{elapsed:?}");
        assert!(matches!(
            cli.list(&root.child("no-existe-drive-deck").unwrap()).await,
            Err(DriveError::NotFound(_))
        ));
    }

    /// Con la cuenta real: descarga el primer archivo de Mis archivos a una
    /// carpeta temporal y comprueba que el progreso llega al tamaño real.
    #[tokio::test]
    #[ignore = "usa la cuenta de Proton Drive del equipo"]
    async fn real_download_reports_progress() {
        use std::sync::atomic::{AtomicU64, Ordering};
        let bin = crate::CliInstaller::default()
            .find()
            .expect("CLI instalado");
        let cli = ProtonCli::new(bin);
        let root = RemotePath::root(Section::MyFiles);
        let file = cli
            .list(&root)
            .await
            .unwrap()
            .into_iter()
            .find(|n| !n.kind.is_container())
            .expect("algún archivo");
        let path = root.child(file.path_segment()).unwrap();
        let dir = std::env::temp_dir().join(format!("deck-real-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let seen = std::sync::Arc::new(AtomicU64::new(0));
        let s = std::sync::Arc::clone(&seen);
        let watch = TransferWatch::new(move |b| {
            s.fetch_max(b, Ordering::Relaxed);
        });
        let summary = cli
            .download(&[path], &dir, ConflictPolicy::Replace, &watch)
            .await
            .unwrap();
        eprintln!(
            "tamaño {:?}; progreso máximo visto {}; resumen {summary:?}",
            file.size,
            seen.load(Ordering::Relaxed)
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Con la cuenta real, solo lectura: estado de compartición, invitaciones y álbumes.
    #[tokio::test]
    #[ignore = "usa la cuenta de Proton Drive del equipo"]
    async fn real_sharing_reads() {
        let bin = crate::CliInstaller::default()
            .find()
            .expect("CLI instalado");
        let cli = ProtonCli::new(bin);
        let root = RemotePath::root(Section::MyFiles);
        let first = cli
            .list(&root)
            .await
            .unwrap()
            .into_iter()
            .next()
            .expect("algún elemento");
        let status = cli
            .share_status(&root.child(first.path_segment()).unwrap())
            .await
            .unwrap();
        let invitations = cli.invitations().await.unwrap();
        let albums = cli.list(&RemotePath::root(Section::Albums)).await.unwrap();
        eprintln!(
            "enlace: {}; personas: {}; invitaciones: {}; álbumes: {}",
            status.link.is_some(),
            status.members.len(),
            invitations.len(),
            albums.len()
        );
    }
}
