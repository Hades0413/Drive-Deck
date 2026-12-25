//! Validación del ayudante privilegiado (separada del `main` para probarla).
//!
//! Modelo de seguridad:
//! - Se ejecuta con `pkexec` tras pedir la contraseña de administrador
//!   (acción polkit `io.github.hades0413.DriveDeck.read-protected`).
//! - **Solo lee**: escribe un flujo `tar` en su salida estándar. No crea, borra,
//!   cambia permisos ni sube nada. La app, como usuario normal, lo extrae en una
//!   carpeta privada y sube desde ahí.
//! - No ejecuta nada que venga del usuario salvo rutas, que se validan y se
//!   pasan a `tar` tras `--`, con `--no-wildcards` (sin comodines ni opciones).

use std::path::{Component, Path, PathBuf};

/// Máximo de rutas por petición (las carpetas cuentan como una).
pub const MAX_PATHS: usize = 1000;

/// `tar` del sistema, con ruta absoluta (pkexec limpia el `PATH`).
pub const TAR: &str = "/usr/bin/tar";

#[derive(Debug, PartialEq, Eq)]
pub enum HelperError {
    NotViaPkexec,
    NoPaths,
    TooMany,
    NotAbsolute(String),
    Traversal(String),
    Missing(String),
    Unsupported(String),
}

impl std::fmt::Display for HelperError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotViaPkexec => write!(f, "este ayudante solo se usa a través de pkexec"),
            Self::NoPaths => write!(f, "no se indicó ninguna ruta"),
            Self::TooMany => write!(f, "demasiadas rutas (máximo {MAX_PATHS})"),
            Self::NotAbsolute(p) => write!(f, "la ruta debe ser absoluta: {p}"),
            Self::Traversal(p) => write!(f, "ruta no permitida: {p}"),
            Self::Missing(p) => write!(f, "no existe: {p}"),
            Self::Unsupported(p) => write!(f, "solo se pueden leer archivos y carpetas: {p}"),
        }
    }
}

/// Valida las rutas y las devuelve relativas a `/` (como las espera `tar -C /`).
///
/// `exists` permite probar sin tocar el disco: devuelve `Some(es_archivo_o_carpeta)`
/// si la ruta existe (sin seguir el último enlace simbólico).
pub fn validate(
    args: &[String],
    exists: impl Fn(&Path) -> Option<bool>,
) -> Result<Vec<PathBuf>, HelperError> {
    if args.is_empty() {
        return Err(HelperError::NoPaths);
    }
    if args.len() > MAX_PATHS {
        return Err(HelperError::TooMany);
    }
    args.iter()
        .map(|raw| {
            let path = Path::new(raw);
            if !path.is_absolute() {
                return Err(HelperError::NotAbsolute(raw.clone()));
            }
            // Sin «..» ni «.»: la ruta que se pide es la que se lee.
            if path
                .components()
                .any(|c| matches!(c, Component::ParentDir | Component::CurDir))
                || raw.contains('\0')
            {
                return Err(HelperError::Traversal(raw.clone()));
            }
            let relative: PathBuf = path
                .components()
                .filter(|c| matches!(c, Component::Normal(_)))
                .collect();
            if relative.as_os_str().is_empty() {
                return Err(HelperError::Traversal(raw.clone())); // «/» entero, no
            }
            match exists(path) {
                None => Err(HelperError::Missing(raw.clone())),
                Some(false) => Err(HelperError::Unsupported(raw.clone())),
                Some(true) => Ok(relative),
            }
        })
        .collect()
}

/// Argumentos de `tar`: crea el flujo en stdout desde `/`, sin comodines,
/// sin salir del sistema de archivos de cada ruta y sin interpretar opciones.
pub fn tar_args(relative: &[PathBuf]) -> Vec<String> {
    let mut args: Vec<String> = [
        "--create",
        "--file=-",
        "--directory=/",
        "--one-file-system",
        "--no-wildcards",
        "--",
    ]
    .iter()
    .map(|s| (*s).to_owned())
    .collect();
    args.extend(relative.iter().map(|p| p.display().to_string()));
    args
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| (*x).to_owned()).collect()
    }

    #[test]
    fn accepts_absolute_existing_paths() {
        let ok = validate(&s(&["/etc/ssh/sshd_config", "/root/notas"]), |_| Some(true)).unwrap();
        assert_eq!(
            ok,
            vec![
                PathBuf::from("etc/ssh/sshd_config"),
                PathBuf::from("root/notas")
            ]
        );
        assert_eq!(
            tar_args(&ok)[5..],
            s(&["--", "etc/ssh/sshd_config", "root/notas"])
        );
    }

    #[test]
    fn rejects_dangerous_input() {
        let yes = |_: &Path| Some(true);
        assert_eq!(validate(&[], yes), Err(HelperError::NoPaths));
        assert!(matches!(
            validate(&s(&["etc/x"]), yes),
            Err(HelperError::NotAbsolute(_))
        ));
        assert!(matches!(
            validate(&s(&["/home/u/../../etc/shadow"]), yes),
            Err(HelperError::Traversal(_))
        ));
        assert!(matches!(
            validate(&s(&["/"]), yes),
            Err(HelperError::Traversal(_))
        ));
        assert!(matches!(
            validate(&s(&["--to-command=sh"]), yes),
            Err(HelperError::NotAbsolute(_))
        ));
        assert!(matches!(
            validate(&s(&["/dev/sda"]), |_| Some(false)),
            Err(HelperError::Unsupported(_))
        ));
        assert!(matches!(
            validate(&s(&["/no/existe"]), |_| None),
            Err(HelperError::Missing(_))
        ));
        let many = vec!["/a".to_owned(); MAX_PATHS + 1];
        assert_eq!(validate(&many, yes), Err(HelperError::TooMany));
    }

    #[test]
    fn wildcards_are_literal() {
        let ok = validate(&s(&["/srv/*"]), |_| Some(true)).unwrap();
        let args = tar_args(&ok);
        assert!(args.contains(&"--no-wildcards".to_owned()));
        assert_eq!(args.last().map(String::as_str), Some("srv/*"));
    }
}
