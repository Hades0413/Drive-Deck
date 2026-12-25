//! [`ProtonCli`]: los puertos de `deck-core` implementados con el CLI oficial.

use std::path::{Path, PathBuf};

use async_trait::async_trait;
use deck_core::{
    AuthService, Browser, ConflictPolicy, DriveError, DriveResult, Editor, Node, RemotePath,
    Sharing, TransferSummary, Transfers, path::validate_name,
};

use crate::args;
use crate::json::{self, CliBatchItem, CliNode, CliTransfer};
use crate::runner::{Runner, timeouts};

/// Dos colas independientes: las operaciones rápidas (listar, renombrar…) no
/// esperan a que termine una subida o descarga larga. Dentro de cada cola, de
/// una en una.
#[derive(Debug, Clone)]
pub struct ProtonCli {
    runner: Runner,
    transfers: Runner,
}

impl ProtonCli {
    pub fn new(binary: PathBuf) -> Self {
        Self {
            runner: Runner::new(binary.clone()),
            transfers: Runner::new(binary),
        }
    }

    /// Ejecuta una operación por lotes y convierte los fallos parciales en error
    /// (el CLI termina con éxito aunque fallen algunos elementos).
    async fn batch(&self, args: Vec<String>) -> DriveResult<()> {
        let out = self.runner.run_ok(&args, timeouts::QUICK).await?;
        let text = out.stdout.trim();
        if text.is_empty() {
            return Ok(());
        }
        match serde_json::from_str::<Vec<CliBatchItem>>(text) {
            Ok(items) => match json::batch_errors(&items) {
                Some(msg) => Err(DriveError::Engine(msg)),
                None => Ok(()),
            },
            // Algunas operaciones no devuelven lote: con éxito basta.
            Err(_) => Ok(()),
        }
    }

    async fn transfer(&self, args: Vec<String>) -> DriveResult<TransferSummary> {
        // upload/download terminan con código 1 si falla algún elemento, pero
        // aun así imprimen el resumen: se usa si existe.
        let out = self.transfers.run(&args, timeouts::TRANSFER).await?;
        match serde_json::from_str::<CliTransfer>(out.stdout.trim()) {
            Ok(summary) => Ok(summary.into()),
            Err(_) if !out.success => Err(crate::runner::classify(&out.stderr)),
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
        let root = RemotePath::root(deck_core::Section::MyFiles);
        match self
            .runner
            .run_ok(&args::info(&root), timeouts::QUICK)
            .await
        {
            Ok(_) => Ok(true),
            Err(DriveError::AuthRequired) => Ok(false),
            Err(e) => Err(e),
        }
    }

    async fn sign_in(&self, on_url: Box<dyn FnOnce(String) + Send>) -> DriveResult<()> {
        let mut on_url = Some(on_url);
        self.runner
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
        self.runner
            .run_ok(&args::sign_out(), timeouts::QUICK)
            .await
            .map(drop)
    }
}

#[async_trait]
impl Browser for ProtonCli {
    async fn list(&self, path: &RemotePath) -> DriveResult<Vec<Node>> {
        let nodes: Vec<CliNode> = self
            .runner
            .run_json(&args::list(path), timeouts::QUICK)
            .await?;
        Ok(nodes.into_iter().map(Node::from).collect())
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
        self.runner
            .run_ok(&args::create_folder(parent, name.trim()), timeouts::QUICK)
            .await
            .map(drop)
    }

    async fn rename(&self, path: &RemotePath, new_name: &str) -> DriveResult<()> {
        validate_name(new_name)?;
        self.runner
            .run_ok(&args::rename(path, new_name.trim()), timeouts::QUICK)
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
        self.runner
            .run_ok(&args::empty_trash(), timeouts::QUICK)
            .await
            .map(drop)
    }
}

#[async_trait]
impl Transfers for ProtonCli {
    async fn upload(
        &self,
        local: &[PathBuf],
        parent: &RemotePath,
        policy: ConflictPolicy,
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
        self.transfer(args::upload(local, parent, policy)).await
    }

    async fn download(
        &self,
        items: &[RemotePath],
        local_dir: &Path,
        policy: ConflictPolicy,
    ) -> DriveResult<TransferSummary> {
        non_empty(items)?;
        self.transfer(args::download(items, local_dir, policy))
            .await
    }
}

#[async_trait]
impl Sharing for ProtonCli {
    async fn public_link(&self, path: &RemotePath) -> DriveResult<String> {
        let v: serde_json::Value = self
            .runner
            .run_json(&args::set_public_link(path), timeouts::QUICK)
            .await?;
        json::find_public_url(&v)
            .ok_or_else(|| DriveError::Engine("el CLI no devolvió el enlace".into()))
    }

    async fn remove_public_link(&self, path: &RemotePath) -> DriveResult<()> {
        self.runner
            .run_ok(&args::remove_public_link(path), timeouts::QUICK)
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
                ConflictPolicy::Skip
            )
            .await,
            Err(DriveError::NotFound(_))
        ));
        assert_eq!(cli.list(&root).await, Err(DriveError::EngineMissing));
    }
}
