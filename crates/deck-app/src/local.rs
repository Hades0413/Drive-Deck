//! Archivos locales: qué se puede leer y cómo subir lo protegido.
//!
//! La app nunca se ejecuta como root. Para lo que el usuario no puede leer:
//! 1. `pkexec` lanza el ayudante (`drive-deck-read-helper`), que muestra la
//!    ventana de contraseña del sistema y **solo lee**: escribe un `tar` en stdout.
//! 2. La app, como usuario, lo extrae en una carpeta privada (0700) y sube desde
//!    ahí. Al terminar, [`Staging`] la borra siempre, también si hubo error.

use std::io::ErrorKind;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};

use deck_core::{DriveError, DriveResult};
use tokio::process::Command;

/// Dónde instala el ayudante el paquete `.deb` (lo fija la política polkit).
pub const HELPER: &str = "/usr/libexec/drive-deck/drive-deck-read-helper";
/// Más allá de esto no se recorre una carpeta buscando lo ilegible.
const SCAN_LIMIT: usize = 200_000;

/// Resultado de revisar lo que se va a subir: qué se puede leer, qué necesita
/// permisos y cuántos bytes suma lo legible (para el progreso).
#[derive(Debug, Default)]
pub struct Scan {
    pub readable: Vec<PathBuf>,
    pub protected: Vec<PathBuf>,
    pub bytes: u64,
}

/// Recorre cada ruta una sola vez: comprueba que se puede leer entera y suma
/// su tamaño (sin seguir enlaces, hasta [`SCAN_LIMIT`] entradas por ruta).
pub fn scan(paths: Vec<PathBuf>) -> Scan {
    let mut out = Scan::default();
    for path in paths {
        let (mut budget, mut bytes) = (SCAN_LIMIT, 0);
        if walk(&path, &mut budget, &mut bytes) {
            out.bytes += bytes;
            out.readable.push(path);
        } else {
            out.protected.push(path);
        }
    }
    out
}

/// Bytes que suman unas rutas legibles (p. ej. las copias de lo protegido).
pub fn total_size(paths: &[PathBuf]) -> u64 {
    scan(paths.to_vec()).bytes
}

fn walk(path: &Path, budget: &mut usize, bytes: &mut u64) -> bool {
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return false;
    };
    if meta.file_type().is_symlink() {
        return true; // el CLI sube el enlace, no lo que apunta
    }
    if meta.is_file() {
        *bytes += meta.len();
        return std::fs::File::open(path).is_ok();
    }
    if !meta.is_dir() {
        return true; // sockets, dispositivos: el CLI los omite
    }
    let Ok(entries) = std::fs::read_dir(path) else {
        return false;
    };
    for entry in entries {
        let Ok(entry) = entry else { return false };
        if *budget == 0 {
            return true;
        }
        *budget -= 1;
        if !walk(&entry.path(), budget, bytes) {
            return false;
        }
    }
    true
}

/// Ruta local que existe pero no se puede abrir (para «Subir desde ruta protegida»).
pub fn exists_privileged(path: &Path) -> bool {
    match std::fs::symlink_metadata(path) {
        Ok(_) => true,
        // Un padre sin permiso de paso también da «permiso denegado»: puede existir.
        Err(e) => e.kind() == ErrorKind::PermissionDenied,
    }
}

/// ¿Está instalado el ayudante?
pub fn helper_available() -> bool {
    Path::new(&helper_path()).is_file()
}

fn helper_path() -> String {
    // Solo en desarrollo se puede apuntar a otro ayudante.
    if cfg!(debug_assertions)
        && let Ok(p) = std::env::var("DRIVE_DECK_HELPER")
    {
        return p;
    }
    HELPER.to_owned()
}

/// Carpeta privada con copias legibles; se borra al soltarla.
#[derive(Debug)]
pub struct Staging {
    root: PathBuf,
    /// Copia de cada ruta pedida, en el mismo orden.
    pub paths: Vec<PathBuf>,
}

impl Drop for Staging {
    fn drop(&mut self) {
        if let Err(e) = std::fs::remove_dir_all(&self.root)
            && e.kind() != ErrorKind::NotFound
        {
            tracing::warn!("no se pudo borrar {}: {e}", self.root.display());
        }
    }
}

/// Carpeta base de las copias temporales (se vacía al arrancar la app).
pub fn staging_base() -> PathBuf {
    crate::services::Services::cache_dir().join("staging")
}

/// Pide la contraseña y copia `protected` a una carpeta privada.
pub async fn stage(protected: &[PathBuf]) -> DriveResult<Staging> {
    stage_with(
        &["pkexec".to_owned(), helper_path()],
        protected,
        &staging_base(),
    )
    .await
}

/// `reader` + rutas absolutas debe escribir un tar (con rutas relativas a `/`) en stdout.
pub async fn stage_with(
    reader: &[String],
    protected: &[PathBuf],
    base: &Path,
) -> DriveResult<Staging> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    if protected.is_empty() {
        return Err(DriveError::Invalid("no hay nada que leer".into()));
    }
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(base)?;
    let root = base.join(format!(
        "{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::DirBuilder::new().mode(0o700).create(&root)?;
    let staging = Staging {
        paths: protected
            .iter()
            .map(|p| root.join(p.strip_prefix("/").unwrap_or(p)))
            .collect(),
        root,
    };

    let (program, fixed) = reader
        .split_first()
        .ok_or(DriveError::Invalid("lector vacío".into()))?;
    let mut producer = Command::new(program)
        .args(fixed)
        .args(protected)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| DriveError::Io(format!("no se pudo pedir permisos: {e}")))?;
    let pipe: Stdio = producer
        .stdout
        .take()
        .ok_or(DriveError::Io("sin salida".into()))?
        .try_into()
        .map_err(|e: std::io::Error| DriveError::Io(e.to_string()))?;
    // Extrae como el usuario: los archivos quedan a su nombre.
    let extractor = Command::new("tar")
        .args([
            "--extract",
            "--file=-",
            "--no-same-owner",
            "--no-same-permissions",
            "--delay-directory-restore",
            "--directory",
        ])
        .arg(&staging.root)
        .stdin(pipe)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| DriveError::Io(format!("no se pudo ejecutar tar: {e}")))?;
    let (read, extract) = tokio::join!(producer.wait_with_output(), extractor.wait_with_output());
    let read = read?;
    let extract = extract?;
    match read.status.code() {
        Some(0) => {}
        // pkexec: 126 = se cerró la ventana de contraseña, 127 = sin autorización.
        Some(126) => {
            return Err(DriveError::Invalid(
                "Se canceló la contraseña: no se subió lo protegido".into(),
            ));
        }
        Some(127) => {
            return Err(DriveError::Invalid(
                "Tu usuario no tiene permiso de administrador para leer esos archivos".into(),
            ));
        }
        _ => {
            let why = String::from_utf8_lossy(&read.stderr);
            return Err(DriveError::Engine(format!(
                "no se pudieron leer: {}",
                why.trim()
            )));
        }
    }
    if !extract.status.success() {
        let why = String::from_utf8_lossy(&extract.stderr);
        tracing::warn!("tar avisó al extraer: {}", why.trim());
    }
    // Archivos que eran 000 o 0400 de root: que el usuario pueda leerlos y borrarlos.
    make_owner_accessible(&staging.root);
    if let Some(missing) = staging
        .paths
        .iter()
        .find(|p| std::fs::symlink_metadata(p).is_err())
    {
        return Err(DriveError::Engine(format!(
            "no se pudo copiar {}",
            missing.display()
        )));
    }
    Ok(staging)
}

fn make_owner_accessible(path: &Path) {
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return;
    };
    if meta.file_type().is_symlink() {
        return;
    }
    let add = if meta.is_dir() { 0o700 } else { 0o600 };
    let mode = meta.permissions().mode() | add;
    let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode));
    if meta.is_dir()
        && let Ok(entries) = std::fs::read_dir(path)
    {
        for e in entries.flatten() {
            make_owner_accessible(&e.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("deck-local-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn detects_unreadable_items() {
        let d = tmp("read");
        let ok = d.join("ok.txt");
        std::fs::write(&ok, "hola").unwrap();
        let locked_dir = d.join("cerrada");
        std::fs::create_dir(&locked_dir).unwrap();
        let secret = locked_dir.join("secreto.txt");
        std::fs::write(&secret, "x").unwrap();
        std::fs::set_permissions(&secret, std::fs::Permissions::from_mode(0o000)).unwrap();
        let scan = scan(vec![ok.clone(), locked_dir.clone()]);
        assert_eq!(scan.readable, vec![ok.clone()]);
        assert_eq!(scan.protected, vec![locked_dir]);
        assert_eq!(scan.bytes, 4);
        assert_eq!(total_size(&[ok]), 4);
        assert!(exists_privileged(&secret));
        assert!(!exists_privileged(&d.join("no-existe")));
        std::fs::set_permissions(&secret, std::fs::Permissions::from_mode(0o600)).unwrap();
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// Mismo flujo que con pkexec, pero el «lector» es un tar sin privilegios.
    #[tokio::test]
    async fn stages_through_a_tar_stream_and_cleans_up() {
        let d = tmp("stage");
        let src = d.join("origen");
        std::fs::create_dir_all(src.join("sub")).unwrap();
        std::fs::write(src.join("sub/a.txt"), "contenido").unwrap();
        let only_owner = src.join("solo-lectura.txt");
        std::fs::write(&only_owner, "r").unwrap();
        std::fs::set_permissions(&only_owner, std::fs::Permissions::from_mode(0o400)).unwrap();
        let reader = vec![
            "bash".to_owned(),
            "-c".into(),
            r#"cd / && exec tar --create --file=- --no-wildcards -- "${@#/}""#.into(),
            "lector".into(),
        ];
        let base = d.join("staging");
        let staged = stage_with(&reader, std::slice::from_ref(&src), &base)
            .await
            .unwrap();
        let copy = &staged.paths[0];
        assert!(copy.ends_with(src.strip_prefix("/").unwrap()));
        assert_eq!(
            std::fs::read_to_string(copy.join("sub/a.txt")).unwrap(),
            "contenido"
        );
        let mode = std::fs::metadata(copy.join("solo-lectura.txt"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o600, 0o600);
        let root_mode = std::fs::metadata(&base).unwrap().permissions().mode() & 0o777;
        assert_eq!(root_mode, 0o700, "carpeta privada");
        drop(staged);
        assert_eq!(
            std::fs::read_dir(&base).unwrap().count(),
            0,
            "se borra al terminar"
        );
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[tokio::test]
    async fn reports_cancelled_password() {
        let d = tmp("cancel");
        let reader = vec!["bash".to_owned(), "-c".into(), "exit 126".into()];
        let err = stage_with(&reader, &[PathBuf::from("/etc/hostname")], &d)
            .await
            .unwrap_err();
        assert!(err.to_string().contains("canceló"), "{err}");
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 0, "sin restos");
        std::fs::remove_dir_all(&d).unwrap();
    }
}
