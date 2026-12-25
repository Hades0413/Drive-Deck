//! Instala y actualiza el CLI oficial sin permisos de administrador.
//!
//! - Fuente: `version.json` de Proton (canal estable), con la SHA-512 de cada binario.
//! - Solo HTTPS y solo desde `proton.me` (también tras redirecciones).
//! - Se descarga a un temporal en la misma carpeta, se verifica la suma y se
//!   sustituye de forma atómica: nunca queda un binario a medias.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use deck_core::{DriveError, DriveResult};
use serde::Deserialize;
use sha2::{Digest, Sha512};
use tokio::io::AsyncWriteExt;

const FEED: &str = "https://proton.me/download/drive/cli/version.json";
const BINARY: &str = "proton-drive";
/// El binario pesa ~92 MB; margen amplio pero acotado.
const MAX_BYTES: u64 = 400 * 1024 * 1024;

/// Versión publicada para esta plataforma.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CliRelease {
    pub version: String,
    pub url: String,
    pub sha512: String,
}

#[derive(Debug, Clone)]
pub struct CliInstaller {
    dir: PathBuf,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Feed {
    releases: Vec<FeedRelease>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct FeedRelease {
    category_name: Option<String>,
    version: String,
    #[serde(default)]
    files: Vec<FeedFile>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct FeedFile {
    url: String,
    sha512_check_sum: Option<String>,
    platform: Option<String>,
}

/// Plataforma tal como la nombra Proton (`linux/x64`, `linux/arm64`).
pub fn platform() -> Option<&'static str> {
    match std::env::consts::ARCH {
        "x86_64" => Some("linux/x64"),
        "aarch64" => Some("linux/arm64"),
        _ => None,
    }
}

/// Versión estable para `platform` con URL de proton.me y SHA-512 válida.
pub fn parse_feed(raw: &str, platform: &str) -> DriveResult<Option<CliRelease>> {
    let feed: Feed = serde_json::from_str(raw)
        .map_err(|e| DriveError::Engine(format!("version.json ilegible: {e}")))?;
    Ok(feed
        .releases
        .into_iter()
        .filter(|r| r.category_name.as_deref() == Some("Stable"))
        .find_map(|r| {
            let f = r
                .files
                .into_iter()
                .find(|f| f.platform.as_deref() == Some(platform))?;
            let sha = f.sha512_check_sum?.to_lowercase();
            let valid = sha.len() == 128 && sha.chars().all(|c| c.is_ascii_hexdigit());
            (valid && f.url.starts_with("https://proton.me/")).then_some(CliRelease {
                version: r.version,
                url: f.url,
                sha512: sha,
            })
        }))
}

/// `Proton Drive CLI cli-drive@0.9.0+75612299` → `0.9.0`.
pub fn parse_version_output(out: &str) -> Option<String> {
    let rest = out.split("cli-drive@").nth(1)?;
    let v: String = rest
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.')
        .collect();
    (!v.is_empty()).then_some(v)
}

/// `a < b` para versiones `x.y.z` numéricas.
pub fn is_newer(candidate: &str, current: &str) -> bool {
    let parse = |s: &str| -> Vec<u64> { s.split('.').map(|p| p.parse().unwrap_or(0)).collect() };
    parse(candidate) > parse(current)
}

fn http() -> DriveResult<reqwest::Client> {
    reqwest::Client::builder()
        .https_only(true)
        .user_agent("drive-deck")
        .connect_timeout(Duration::from_secs(15))
        .build()
        .map_err(|e| DriveError::Engine(e.to_string()))
}

impl Default for CliInstaller {
    fn default() -> Self {
        let dir = directories::ProjectDirs::from("io.github", "hades0413", "drive-deck")
            .map(|d| d.data_dir().join("bin"))
            .unwrap_or_else(|| PathBuf::from(".drive-deck/bin"));
        Self { dir }
    }
}

impl CliInstaller {
    pub fn with_dir(dir: PathBuf) -> Self {
        Self { dir }
    }

    /// Donde la app instala su propia copia.
    pub fn managed_path(&self) -> PathBuf {
        self.dir.join(BINARY)
    }

    /// El CLI a usar: `DRIVE_DECK_CLI` (pruebas), la copia gestionada por la
    /// app o, si no, uno ya instalado en el sistema.
    pub fn find(&self) -> Option<PathBuf> {
        if let Some(p) = std::env::var_os("DRIVE_DECK_CLI").map(PathBuf::from) {
            return is_executable(&p).then_some(p);
        }
        let home_bin = directories::BaseDirs::new().map(|b| b.home_dir().join(".local/bin"));
        std::iter::once(self.managed_path())
            .chain(home_bin.map(|d| d.join(BINARY)))
            .chain(["/usr/local/bin", "/usr/bin"].map(|d| Path::new(d).join(BINARY)))
            .find(|p| is_executable(p))
    }

    /// Versión del CLI indicado.
    pub async fn installed_version(binary: &Path) -> Option<String> {
        let out = tokio::process::Command::new(binary)
            .arg("version")
            .stdin(std::process::Stdio::null())
            .output()
            .await
            .ok()?;
        parse_version_output(&String::from_utf8_lossy(&out.stdout))
    }

    /// Última versión estable publicada para esta máquina.
    pub async fn latest(&self) -> DriveResult<CliRelease> {
        let platform = platform()
            .ok_or_else(|| DriveError::Engine("arquitectura no soportada por el CLI".into()))?;
        let raw = http()?
            .get(FEED)
            .timeout(Duration::from_secs(30))
            .send()
            .await
            .map_err(|e| DriveError::Engine(format!("sin conexión con proton.me: {e}")))?
            .error_for_status()
            .map_err(|e| DriveError::Engine(e.to_string()))?
            .text()
            .await
            .map_err(|e| DriveError::Engine(e.to_string()))?;
        parse_feed(&raw, platform)?
            .ok_or_else(|| DriveError::Engine("no hay versión estable para este equipo".into()))
    }

    /// Descarga, verifica e instala `release`. `progress` recibe (bytes, total).
    pub async fn install(
        &self,
        release: &CliRelease,
        mut progress: impl FnMut(u64, Option<u64>) + Send,
    ) -> DriveResult<PathBuf> {
        tokio::fs::create_dir_all(&self.dir).await?;
        let tmp = self.dir.join(format!(".{BINARY}.part"));
        let result = async {
            let mut resp = http()?
                .get(&release.url)
                .timeout(Duration::from_secs(30 * 60))
                .send()
                .await
                .map_err(|e| DriveError::Engine(format!("descarga fallida: {e}")))?;
            if resp.url().host_str() != Some("proton.me") {
                return Err(DriveError::Engine(
                    "la descarga acabó fuera de proton.me; no se instala".into(),
                ));
            }
            let resp_status = resp.status();
            if !resp_status.is_success() {
                return Err(DriveError::Engine(format!(
                    "descarga fallida: HTTP {resp_status}"
                )));
            }
            let total = resp.content_length();
            let mut file = tokio::fs::File::create(&tmp).await?;
            let mut hasher = Sha512::new();
            let mut done: u64 = 0;
            while let Some(chunk) = resp
                .chunk()
                .await
                .map_err(|e| DriveError::Engine(format!("descarga interrumpida: {e}")))?
            {
                done += chunk.len() as u64;
                if done > MAX_BYTES {
                    return Err(DriveError::Engine("archivo demasiado grande".into()));
                }
                hasher.update(&chunk);
                file.write_all(&chunk).await?;
                progress(done, total);
            }
            file.flush().await?;
            file.sync_all().await?;
            drop(file);
            let got: String = hasher
                .finalize()
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect();
            if got != release.sha512 {
                return Err(DriveError::Engine(
                    "¡la suma SHA-512 no coincide con la oficial! No se instala".into(),
                ));
            }
            tokio::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755)).await?;
            let dest = self.managed_path();
            tokio::fs::rename(&tmp, &dest).await?;
            Ok(dest)
        }
        .await;
        if result.is_err() {
            let _ = tokio::fs::remove_file(&tmp).await;
        }
        result
    }
}

fn is_executable(p: &Path) -> bool {
    std::fs::metadata(p).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed(sha: &str, url: &str) -> String {
        format!(
            r#"{{"Releases":[
              {{"CategoryName":"Beta","Version":"1.0.0","Files":[{{"Url":"https://proton.me/b","Sha512CheckSum":"{sha}","Platform":"linux/x64"}}]}},
              {{"CategoryName":"Stable","Version":"0.9.0","ReleaseDate":"2026-10-05","Files":[
                {{"Url":"https://proton.me/mac","Sha512CheckSum":"{sha}","Platform":"macos/arm64"}},
                {{"Url":"{url}","Sha512CheckSum":"{sha}","Platform":"linux/x64"}}]}}]}}"#
        )
    }

    #[test]
    fn picks_stable_release_for_platform() {
        let sha = "ab".repeat(64);
        let r = parse_feed(
            &feed(
                &sha,
                "https://proton.me/download/drive/cli/0.9.0/linux-x64/proton-drive",
            ),
            "linux/x64",
        )
        .unwrap()
        .unwrap();
        assert_eq!(r.version, "0.9.0", "ignora la beta");
        assert_eq!(r.sha512, sha);
        assert!(
            parse_feed(&feed(&sha, "https://evil.example/x"), "linux/x64")
                .unwrap()
                .is_none()
        );
        assert!(
            parse_feed(&feed("corta", "https://proton.me/x"), "linux/x64")
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn versions() {
        assert_eq!(
            parse_version_output(
                "Proton Drive CLI cli-drive@0.9.0+75612299\nProton Drive SDK js@0.22.2"
            )
            .as_deref(),
            Some("0.9.0")
        );
        assert!(is_newer("0.10.0", "0.9.0"));
        assert!(!is_newer("0.9.0", "0.9.0"));
    }

    /// Con red: instala de verdad en una carpeta temporal y comprueba la versión.
    #[tokio::test]
    #[ignore = "usa la red y descarga ~92 MB"]
    async fn real_install_is_verified() {
        let dir = std::env::temp_dir().join(format!("deck-cli-test-{}", std::process::id()));
        let inst = CliInstaller::with_dir(dir.clone());
        let release = inst.latest().await.unwrap();
        let path = inst.install(&release, |_, _| {}).await.unwrap();
        let v = CliInstaller::installed_version(&path).await;
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(v.as_deref(), Some(release.version.as_str()));
    }
}
