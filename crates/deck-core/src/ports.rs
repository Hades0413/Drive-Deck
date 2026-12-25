//! Puertos: lo que la app necesita de un motor de Proton Drive.
//!
//! Interfaces pequeñas y separadas por responsabilidad (principio de
//! segregación): un componente que solo lista depende de [`Browser`], no de
//! todo. [`DriveService`] las agrupa para quien necesite el conjunto.

use std::path::{Path, PathBuf};

use async_trait::async_trait;

use crate::error::DriveResult;
use crate::node::Node;
use crate::path::RemotePath;
use crate::transfer::{ConflictPolicy, TransferSummary, TransferWatch};

/// Inicio y cierre de sesión.
#[async_trait]
pub trait AuthService: Send + Sync {
    /// ¿Hay una sesión válida?
    async fn is_signed_in(&self) -> DriveResult<bool>;

    /// Inicia sesión en el navegador. `on_url` recibe la dirección que hay que
    /// abrir (por si el navegador no se abre solo). Termina al completarse.
    async fn sign_in(&self, on_url: Box<dyn FnOnce(String) + Send>) -> DriveResult<()>;

    async fn sign_out(&self) -> DriveResult<()>;
}

/// Lectura.
#[async_trait]
pub trait Browser: Send + Sync {
    async fn list(&self, path: &RemotePath) -> DriveResult<Vec<Node>>;

    /// Bytes que ocupa una carpeta (incluye lo que tiene en la papelera).
    async fn folder_size(&self, path: &RemotePath) -> DriveResult<u64>;
}

/// Cambios sobre elementos remotos.
#[async_trait]
pub trait Editor: Send + Sync {
    async fn create_folder(&self, parent: &RemotePath, name: &str) -> DriveResult<()>;
    async fn rename(&self, path: &RemotePath, new_name: &str) -> DriveResult<()>;
    async fn move_to(&self, items: &[RemotePath], target: &RemotePath) -> DriveResult<()>;
    async fn trash(&self, items: &[RemotePath]) -> DriveResult<()>;
    async fn restore(&self, items: &[RemotePath]) -> DriveResult<()>;
    /// Borra para siempre (solo elementos ya en la papelera).
    async fn delete_forever(&self, items: &[RemotePath]) -> DriveResult<()>;
    async fn empty_trash(&self) -> DriveResult<()>;
}

/// Subidas y descargas. `watch` recibe el progreso si el motor puede darlo.
#[async_trait]
pub trait Transfers: Send + Sync {
    async fn upload(
        &self,
        local: &[PathBuf],
        parent: &RemotePath,
        policy: ConflictPolicy,
        watch: &TransferWatch,
    ) -> DriveResult<TransferSummary>;

    async fn download(
        &self,
        items: &[RemotePath],
        local_dir: &Path,
        policy: ConflictPolicy,
        watch: &TransferWatch,
    ) -> DriveResult<TransferSummary>;

    /// Descarga rápida de un archivo pequeño para abrirlo. Puede usar una
    /// sesión ya abierta en vez de un proceso nuevo; por defecto, `download`.
    async fn fetch(&self, item: &RemotePath, local_dir: &Path) -> DriveResult<TransferSummary> {
        self.download(
            std::slice::from_ref(item),
            local_dir,
            ConflictPolicy::Replace,
            &TransferWatch::default(),
        )
        .await
    }
}

/// Enlaces públicos.
#[async_trait]
pub trait Sharing: Send + Sync {
    /// Crea (o devuelve) el enlace público de solo lectura y lo devuelve.
    async fn public_link(&self, path: &RemotePath) -> DriveResult<String>;
    async fn remove_public_link(&self, path: &RemotePath) -> DriveResult<()>;
}

/// Todo junto: lo que implementa un motor completo.
pub trait DriveService: AuthService + Browser + Editor + Transfers + Sharing {}

impl<T: AuthService + Browser + Editor + Transfers + Sharing> DriveService for T {}
