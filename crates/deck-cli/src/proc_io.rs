//! Progreso sin ayuda del CLI: el kernel cuenta los bytes que escribe cada
//! proceso (`/proc/<pid>/io`, campo `wchar`). Al subir son los bloques cifrados
//! que salen por la red; al descargar, el archivo que se escribe en disco.
//! Leerlo cuesta una lectura de un archivo virtual: nada de CPU ni de red.

/// Bytes escritos hasta ahora por el proceso `pid` (si sigue vivo y es nuestro).
pub fn written_bytes(pid: u32) -> Option<u64> {
    parse_wchar(&std::fs::read_to_string(format!("/proc/{pid}/io")).ok()?)
}

fn parse_wchar(text: &str) -> Option<u64> {
    text.lines()
        .find_map(|l| l.strip_prefix("wchar:"))
        .and_then(|v| v.trim().parse().ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_the_kernel_format() {
        let sample = "rchar: 7088\nwchar: 123456\nsyscr: 11\nsyscw: 3\n";
        assert_eq!(parse_wchar(sample), Some(123_456));
        assert_eq!(parse_wchar("rchar: 1\n"), None);
    }

    #[test]
    fn reads_its_own_process() {
        assert!(written_bytes(std::process::id()).is_some());
        assert_eq!(written_bytes(u32::MAX), None);
    }
}
