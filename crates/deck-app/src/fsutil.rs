//! Utilidades de disco compartidas: escritura privada y atómica.

use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

/// Escribe `bytes` en `path` con permisos 0600 sin dejar nunca un archivo a
/// medias: se escribe al lado y se renombra (operación atómica).
pub fn write_private_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = std::path::PathBuf::from(tmp);
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&tmp)?;
    f.write_all(bytes)?;
    f.sync_data()?;
    drop(f);
    std::fs::rename(&tmp, path)
}

/// `$XDG_CONFIG_HOME/drive-deck` (o `~/.config/drive-deck`).
pub fn config_dir() -> std::path::PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".config")))
        .unwrap_or_else(std::env::temp_dir)
        .join("drive-deck")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn writes_private_and_replaces() {
        let dir = std::env::temp_dir().join(format!("deck-fsutil-{}", std::process::id()));
        let file = dir.join("sub/a.json");
        write_private_atomic(&file, b"uno").unwrap();
        write_private_atomic(&file, b"dos").unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), b"dos");
        let mode = std::fs::metadata(&file).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        assert!(!dir.join("sub/a.json.tmp").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
