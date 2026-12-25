//! Ejecución del CLI: un proceso por operación, sin shell, con tiempo máximo.
//!
//! El CLI guarda caché y un bloqueo de eventos en disco, así que las
//! operaciones se ejecutan de una en una (semáforo) para no pisarse.

use std::path::PathBuf;
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use deck_core::{DriveError, DriveResult};
use serde::de::DeserializeOwned;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;
use tokio::sync::Semaphore;

/// Salida de una ejecución.
#[derive(Debug)]
pub struct Output {
    pub success: bool,
    pub stdout: String,
    pub stderr: String,
}

#[derive(Debug, Clone)]
pub struct Runner {
    binary: PathBuf,
    permits: Arc<Semaphore>,
}

/// Tiempos máximos por tipo de operación.
pub mod timeouts {
    use std::time::Duration;
    pub const QUICK: Duration = Duration::from_secs(60);
    pub const TRANSFER: Duration = Duration::from_secs(6 * 3600);
    pub const SIGN_IN: Duration = Duration::from_secs(10 * 60);
}

impl Runner {
    pub fn new(binary: PathBuf) -> Self {
        Self {
            binary,
            permits: Arc::new(Semaphore::new(1)),
        }
    }

    pub fn binary(&self) -> &PathBuf {
        &self.binary
    }

    fn command(&self, args: &[String]) -> Command {
        let mut cmd = Command::new(&self.binary);
        cmd.args(args)
            .arg("--json")
            // Sin colores ni preguntas: la salida la lee un programa.
            .env("NO_COLOR", "1")
            .stdin(Stdio::null())
            .kill_on_drop(true);
        cmd
    }

    /// Ejecuta y devuelve la salida tal cual.
    pub async fn run(&self, args: &[String], timeout: Duration) -> DriveResult<Output> {
        let _turn = self
            .permits
            .acquire()
            .await
            .map_err(|_| DriveError::Engine("cerrando".into()))?;
        tracing::debug!(?args, "proton-drive");
        let out = tokio::time::timeout(timeout, self.command(args).output())
            .await
            .map_err(|_| DriveError::Timeout)?
            .map_err(|e| match e.kind() {
                std::io::ErrorKind::NotFound | std::io::ErrorKind::PermissionDenied => {
                    DriveError::EngineMissing
                }
                _ => DriveError::Io(e.to_string()),
            })?;
        Ok(Output {
            success: out.status.success(),
            stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
        })
    }

    /// Ejecuta y exige éxito.
    pub async fn run_ok(&self, args: &[String], timeout: Duration) -> DriveResult<Output> {
        let out = self.run(args, timeout).await?;
        if out.success {
            Ok(out)
        } else {
            Err(classify(&out.stderr))
        }
    }

    /// Ejecuta, exige éxito y lee la salida como JSON.
    pub async fn run_json<T: DeserializeOwned>(
        &self,
        args: &[String],
        timeout: Duration,
    ) -> DriveResult<T> {
        let out = self.run_ok(args, timeout).await?;
        serde_json::from_str(out.stdout.trim())
            .map_err(|e| DriveError::Engine(format!("respuesta inesperada del CLI: {e}")))
    }

    /// Lanza `args` y entrega cada línea de stdout a `on_line` mientras se
    /// ejecuta (inicio de sesión: la URL llega antes de terminar).
    pub async fn run_streaming(
        &self,
        args: &[String],
        timeout: Duration,
        mut on_line: impl FnMut(&str) + Send,
    ) -> DriveResult<()> {
        let _turn = self
            .permits
            .acquire()
            .await
            .map_err(|_| DriveError::Engine("cerrando".into()))?;
        let mut child = self
            .command(args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| match e.kind() {
                std::io::ErrorKind::NotFound => DriveError::EngineMissing,
                _ => DriveError::Io(e.to_string()),
            })?;
        let stdout = child
            .stdout
            .take()
            .ok_or(DriveError::Io("sin salida".into()))?;
        let mut stderr = child
            .stderr
            .take()
            .ok_or(DriveError::Io("sin salida".into()))?;
        let work = async {
            let mut lines = BufReader::new(stdout).lines();
            while let Some(line) = lines.next_line().await? {
                on_line(&line);
            }
            let mut err = String::new();
            tokio::io::AsyncReadExt::read_to_string(&mut stderr, &mut err).await?;
            let status = child.wait().await?;
            Ok::<_, std::io::Error>((status.success(), err))
        };
        let (ok, err) = tokio::time::timeout(timeout, work)
            .await
            .map_err(|_| DriveError::Timeout)??;
        if ok { Ok(()) } else { Err(classify(&err)) }
    }
}

/// Traduce el mensaje de error del CLI a un error del dominio.
pub fn classify(stderr: &str) -> DriveError {
    let msg = stderr
        .lines()
        .map(str::trim)
        .rfind(|l| !l.is_empty())
        .unwrap_or("el CLI terminó con error")
        .trim_start_matches("Error: ")
        .to_owned();
    let lower = msg.to_lowercase();
    if lower.contains("login first")
        || lower.contains("not logged in")
        || lower.contains("session expired")
    {
        DriveError::AuthRequired
    } else if lower.contains("not found") || lower.contains("does not exist") {
        DriveError::NotFound(msg)
    } else {
        DriveError::Engine(msg)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_errors() {
        assert_eq!(
            classify("You need to login first\n"),
            DriveError::AuthRequired
        );
        assert!(matches!(
            classify("Error: Node not found: /my-files/x"),
            DriveError::NotFound(_)
        ));
        assert_eq!(
            classify("algo\nError: Quota exceeded\n"),
            DriveError::Engine("Quota exceeded".into())
        );
        assert_eq!(
            classify(""),
            DriveError::Engine("el CLI terminó con error".into())
        );
    }

    #[tokio::test]
    async fn missing_binary_is_reported() {
        let r = Runner::new("/nonexistent/proton-drive".into());
        let e = r
            .run(&["version".into()], timeouts::QUICK)
            .await
            .unwrap_err();
        assert_eq!(e, DriveError::EngineMissing);
    }
}
