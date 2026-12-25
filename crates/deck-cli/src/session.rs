//! Sesión persistente del CLI (su shell interactivo).
//!
//! Lanzar `proton-drive` por operación cuesta unos 3 s: arranque de Node,
//! carga de la sesión, las «shares» y las claves. En el shell ese coste se paga
//! una vez y cada orden tarda lo que tarda la red (unos 0,4 s al listar).
//!
//! - Protocolo: se escribe una línea por orden. La salida de una orden es lo que
//!   el CLI imprime hasta el siguiente indicador `proton-drive> `. Los errores
//!   llegan por stderr (un `Node not found: …` sin nada en stdout).
//! - Una orden a la vez (mutex). Si una orden se pasa de tiempo, el proceso se
//!   mata: su estado ya no es fiable.
//! - Tras [`IDLE`] sin uso, el proceso se cierra solo y no consume nada en
//!   segundo plano; la siguiente orden lo vuelve a abrir.

use std::path::PathBuf;
use std::process::Stdio;
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use deck_core::{DriveError, DriveResult};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};
use tokio::sync::Mutex;

const PROMPT: &[u8] = b"proton-drive> ";
/// Cierre por inactividad.
pub const IDLE: Duration = Duration::from_secs(120);
/// Arranque: Node + sesión + claves.
const START_TIMEOUT: Duration = Duration::from_secs(45);

/// Salida de una orden.
#[derive(Debug, Default)]
pub struct Reply {
    pub stdout: String,
    pub stderr: String,
}

#[derive(Debug)]
struct Live {
    child: Child,
    stdin: ChildStdin,
    stdout: ChildStdout,
    buffer: Vec<u8>,
    stderr: Arc<std::sync::Mutex<Vec<u8>>>,
    last_used: Instant,
}

#[derive(Debug, Clone)]
pub struct Shell {
    binary: PathBuf,
    live: Arc<Mutex<Option<Live>>>,
}

/// Una orden como línea del shell: cada argumento entre comillas dobles con
/// `\` y `"` escapados (el shell del CLI entiende esas dos secuencias; `\/`
/// llega intacto como el escape de `/` en nombres).
pub fn command_line(args: &[String]) -> DriveResult<String> {
    let mut line = String::new();
    for a in args {
        if a.contains(['\n', '\r', '\0']) {
            return Err(DriveError::Invalid(
                "el nombre no puede tener saltos de línea".into(),
            ));
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push('"');
        line.push_str(&a.replace('\\', "\\\\").replace('"', "\\\""));
        line.push('"');
    }
    line.push_str(" --json\n");
    Ok(line)
}

/// Posición del indicador que cierra una salida: al principio del búfer o tras
/// un salto de línea (así un nombre que contenga el texto no confunde).
pub fn find_prompt(buf: &[u8]) -> Option<usize> {
    if buf.starts_with(PROMPT) {
        return Some(0);
    }
    buf.windows(PROMPT.len() + 1)
        .position(|w| w[0] == b'\n' && &w[1..] == PROMPT)
        .map(|i| i + 1)
}

impl Shell {
    pub fn new(binary: PathBuf) -> Self {
        Self {
            binary,
            live: Arc::new(Mutex::new(None)),
        }
    }

    /// Cierra el proceso (tras iniciar o cerrar sesión, o por error).
    pub async fn reset(&self) {
        if let Some(mut live) = self.live.lock().await.take() {
            let _ = live.child.start_kill();
        }
    }

    /// Ejecuta una orden; arranca el shell si hace falta.
    pub async fn run(&self, args: &[String], timeout: Duration) -> DriveResult<Reply> {
        let line = command_line(args)?;
        let mut guard = self.live.lock().await;
        if guard
            .as_mut()
            .is_none_or(|l| l.child.try_wait().ok().flatten().is_some())
        {
            *guard = Some(self.start().await?);
            self.spawn_reaper();
        }
        let live = guard.as_mut().expect("arrancado");
        tracing::debug!(args = ?crate::args::redacted(args), "shell");
        match tokio::time::timeout(timeout, exchange(live, &line)).await {
            Ok(Ok(reply)) => {
                live.last_used = Instant::now();
                Ok(reply)
            }
            Ok(Err(e)) => {
                guard.take().map(|mut l| l.child.start_kill());
                Err(e)
            }
            Err(_) => {
                guard.take().map(|mut l| l.child.start_kill());
                Err(DriveError::Timeout)
            }
        }
    }

    async fn start(&self) -> DriveResult<Live> {
        let mut child = Command::new(&self.binary)
            .env("NO_COLOR", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .map_err(|e| match e.kind() {
                std::io::ErrorKind::NotFound | std::io::ErrorKind::PermissionDenied => {
                    DriveError::EngineMissing
                }
                _ => DriveError::Io(e.to_string()),
            })?;
        let stdin = child
            .stdin
            .take()
            .ok_or(DriveError::Io("sin stdin".into()))?;
        let stdout = child
            .stdout
            .take()
            .ok_or(DriveError::Io("sin stdout".into()))?;
        let mut err_pipe = child
            .stderr
            .take()
            .ok_or(DriveError::Io("sin stderr".into()))?;
        let stderr = Arc::new(std::sync::Mutex::new(Vec::new()));
        let sink = Arc::clone(&stderr);
        tokio::spawn(async move {
            let mut chunk = [0u8; 4096];
            while let Ok(n) = err_pipe.read(&mut chunk).await {
                if n == 0 {
                    break;
                }
                if let Ok(mut b) = sink.lock() {
                    b.extend_from_slice(&chunk[..n]);
                }
            }
        });
        let mut live = Live {
            child,
            stdin,
            stdout,
            buffer: Vec::with_capacity(16 * 1024),
            stderr,
            last_used: Instant::now(),
        };
        // Hasta el primer indicador: el shell está listo.
        tokio::time::timeout(START_TIMEOUT, read_until_prompt(&mut live))
            .await
            .map_err(|_| DriveError::Timeout)??;
        take_stderr(&live);
        Ok(live)
    }

    /// Cierra el proceso tras [`IDLE`] sin uso. Guarda solo una referencia débil:
    /// si el motor desaparece, la tarea termina.
    fn spawn_reaper(&self) {
        let weak: Weak<Mutex<Option<Live>>> = Arc::downgrade(&self.live);
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_secs(15)).await;
                let Some(live) = weak.upgrade() else { return };
                let Ok(mut guard) = live.try_lock() else {
                    continue;
                };
                match guard.as_ref() {
                    None => return,
                    Some(l) if l.last_used.elapsed() >= IDLE => {
                        if let Some(mut l) = guard.take() {
                            let _ = l.child.start_kill();
                            tracing::debug!("shell cerrado por inactividad");
                        }
                        return;
                    }
                    Some(_) => {}
                }
            }
        });
    }
}

async fn exchange(live: &mut Live, line: &str) -> DriveResult<Reply> {
    take_stderr(live);
    live.stdin.write_all(line.as_bytes()).await?;
    live.stdin.flush().await?;
    let out = read_until_prompt(live).await?;
    let stdout = String::from_utf8_lossy(&out).trim().to_owned();
    // Linux escribe en tuberías de forma síncrona: el error ya está en la
    // tubería; se da un margen corto para que el lector lo recoja.
    let mut stderr = take_stderr(live);
    if stdout.is_empty() && stderr.is_empty() {
        for _ in 0..10 {
            tokio::time::sleep(Duration::from_millis(5)).await;
            stderr = take_stderr(live);
            if !stderr.is_empty() {
                break;
            }
        }
    }
    Ok(Reply { stdout, stderr })
}

/// Lee hasta el siguiente indicador y devuelve lo anterior (sin el indicador).
async fn read_until_prompt(live: &mut Live) -> DriveResult<Vec<u8>> {
    let mut chunk = [0u8; 16 * 1024];
    loop {
        if let Some(i) = find_prompt(&live.buffer) {
            let out = live.buffer[..i].to_vec();
            live.buffer.drain(..i + PROMPT.len());
            return Ok(out);
        }
        let n = live.stdout.read(&mut chunk).await?;
        if n == 0 {
            let err = take_stderr(live);
            return Err(if err.is_empty() {
                DriveError::Engine("el CLI se cerró".into())
            } else {
                crate::runner::classify(&err)
            });
        }
        live.buffer.extend_from_slice(&chunk[..n]);
    }
}

fn take_stderr(live: &Live) -> String {
    live.stderr
        .lock()
        .map(|mut b| String::from_utf8_lossy(&std::mem::take(&mut *b)).into_owned())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_every_argument() {
        let args = vec![
            "filesystem".to_owned(),
            "rename".into(),
            r"/my-files/a\/b".into(),
            r#"dice "hola" \ ya"#.into(),
        ];
        assert_eq!(
            command_line(&args).unwrap(),
            "\"filesystem\" \"rename\" \"/my-files/a\\\\/b\" \"dice \\\"hola\\\" \\\\ ya\" --json\n"
        );
        assert!(command_line(&["a\nb".to_owned()]).is_err());
    }

    #[test]
    fn finds_prompt_only_at_line_start() {
        assert_eq!(find_prompt(b"proton-drive> "), Some(0));
        assert_eq!(find_prompt(b"[\n]\nproton-drive> "), Some(4));
        assert_eq!(find_prompt(b"{\"name\":\"x proton-drive> y\"}"), None);
        assert_eq!(find_prompt(b"[\n"), None);
    }

    /// Shell falso: imita indicador, salida y errores del CLI.
    #[tokio::test]
    async fn talks_to_a_shell() {
        let dir = std::env::temp_dir().join(format!("deck-shell-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let fake = dir.join("fake-shell");
        std::fs::write(
            &fake,
            "#!/usr/bin/env bash\nprintf 'proton-drive> '\nwhile IFS= read -r l; do\n  case \"$l\" in\n    *'\"bad\"'*) echo 'Node not found: x' >&2;;\n    *) echo '[{\"ok\":1}]';;\n  esac\n  printf 'proton-drive> '\ndone\n",
        )
        .unwrap();
        std::fs::set_permissions(&fake, std::os::unix::fs::PermissionsExt::from_mode(0o755))
            .unwrap();
        let shell = Shell::new(fake);
        let ok = shell
            .run(&["list".into()], Duration::from_secs(5))
            .await
            .unwrap();
        assert_eq!(ok.stdout, "[{\"ok\":1}]");
        let bad = shell
            .run(&["bad".into()], Duration::from_secs(5))
            .await
            .unwrap();
        assert_eq!(
            (bad.stdout.as_str(), bad.stderr.trim()),
            ("", "Node not found: x")
        );
        let again = shell
            .run(&["list".into()], Duration::from_secs(5))
            .await
            .unwrap();
        assert_eq!(again.stdout, "[{\"ok\":1}]");
        shell.reset().await;
        let _ = std::fs::remove_dir_all(&dir);
    }
}
