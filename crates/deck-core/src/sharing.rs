//! Compartir: enlaces públicos (con contraseña y caducidad opcionales),
//! personas con acceso e invitaciones recibidas.

use crate::error::{DriveError, DriveResult};

/// Texto sensible (contraseña de un enlace): nunca aparece en `Debug` ni en
/// registros. Se lee explícitamente con [`Secret::expose`].
#[derive(Clone, PartialEq, Eq, Default)]
pub struct Secret(String);

impl Secret {
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    pub fn expose(&self) -> &str {
        &self.0
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret(•••)")
    }
}

/// Permiso de quien recibe el acceso.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Role {
    #[default]
    Viewer,
    Editor,
    Admin,
}

impl Role {
    pub fn label(self) -> &'static str {
        match self {
            Self::Viewer => "Lector",
            Self::Editor => "Editor",
            Self::Admin => "Administrador",
        }
    }

    /// Nombre que usa el motor.
    pub fn engine(self) -> &'static str {
        match self {
            Self::Viewer => "viewer",
            Self::Editor => "editor",
            Self::Admin => "admin",
        }
    }

    pub fn from_engine(s: &str) -> Self {
        match s {
            "editor" => Self::Editor,
            "admin" => Self::Admin,
            _ => Self::Viewer,
        }
    }
}

/// Cómo se quiere el enlace público. Guardarlo **sustituye** la configuración
/// anterior: si no se indica contraseña, el enlace queda sin ella.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LinkSettings {
    /// Lector o editor (los enlaces no admiten administrador).
    pub role: Role,
    pub password: Option<Secret>,
    /// Fecha de caducidad `AAAA-MM-DD`.
    pub expires: Option<String>,
}

impl LinkSettings {
    /// Comprueba antes de llamar al motor.
    pub fn validate(&self) -> DriveResult<()> {
        if self.role == Role::Admin {
            return Err(DriveError::Invalid(
                "un enlace no puede ser de administrador".into(),
            ));
        }
        if let Some(p) = &self.password {
            let n = p.expose().chars().count();
            if !(8..=50).contains(&n) {
                return Err(DriveError::Invalid(
                    "la contraseña del enlace debe tener entre 8 y 50 caracteres".into(),
                ));
            }
            if p.expose().chars().any(char::is_control) {
                return Err(DriveError::Invalid(
                    "la contraseña tiene caracteres no válidos".into(),
                ));
            }
        }
        if let Some(d) = &self.expires
            && !is_iso_date(d)
        {
            return Err(DriveError::Invalid(format!(
                "fecha de caducidad no válida: «{d}» (usa AAAA-MM-DD)"
            )));
        }
        Ok(())
    }
}

/// `AAAA-MM-DD` con mes y día razonables.
pub fn is_iso_date(s: &str) -> bool {
    let b = s.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return false;
    }
    let num = |r: std::ops::Range<usize>| s[r].parse::<u32>().ok();
    matches!(
        (num(0..4), num(5..7), num(8..10)),
        (Some(y), Some(m), Some(d)) if y >= 2000 && (1..=12).contains(&m) && (1..=31).contains(&d)
    )
}

/// Enlace público tal como está ahora.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublicLink {
    pub url: String,
    pub role: Role,
    pub password: Option<Secret>,
    /// Fecha de caducidad `AAAA-MM-DD`.
    pub expires: Option<String>,
    pub downloads: u64,
}

/// Persona con acceso (o invitada, pendiente de aceptar).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Member {
    pub email: String,
    pub role: Role,
    pub pending: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ShareStatus {
    pub link: Option<PublicLink>,
    pub members: Vec<Member>,
}

/// Invitación recibida para acceder a algo de otra persona.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Invitation {
    pub uid: String,
    /// Qué se comparte, si el motor lo dice.
    pub name: Option<String>,
    /// Quién invita, si el motor lo dice.
    pub from: Option<String>,
    pub role: Role,
}

/// Correo con forma válida (sin espacios, una `@`, dominio con punto).
pub fn is_email(s: &str) -> bool {
    let s = s.trim();
    let Some((user, domain)) = s.split_once('@') else {
        return false;
    };
    !user.is_empty()
        && domain.contains('.')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
        && !s.chars().any(|c| c.is_whitespace() || c.is_control())
        && !domain.contains('@')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secrets_never_print() {
        let s = Secret::new("hunter2-largo");
        assert_eq!(format!("{s:?}"), "Secret(•••)");
        let link = LinkSettings {
            password: Some(s),
            ..Default::default()
        };
        assert!(!format!("{link:?}").contains("hunter2"));
    }

    #[test]
    fn validates_link_settings() {
        let ok = LinkSettings {
            role: Role::Editor,
            password: Some(Secret::new("12345678")),
            expires: Some("2027-01-10".into()),
        };
        assert!(ok.validate().is_ok());
        let short = LinkSettings {
            password: Some(Secret::new("corta")),
            ..Default::default()
        };
        assert!(short.validate().is_err());
        let bad_date = LinkSettings {
            expires: Some("10/01/2027".into()),
            ..Default::default()
        };
        assert!(bad_date.validate().is_err());
        let admin = LinkSettings {
            role: Role::Admin,
            ..Default::default()
        };
        assert!(admin.validate().is_err());
        assert!(!is_iso_date("2027-13-01"));
    }

    #[test]
    fn emails() {
        assert!(is_email("ana@example.com"));
        assert!(!is_email("ana@localhost"));
        assert!(!is_email("ana example@example.com"));
        assert!(!is_email("@example.com"));
        assert!(!is_email("ana@@example.com"));
    }

    #[test]
    fn roles_round_trip() {
        for r in [Role::Viewer, Role::Editor, Role::Admin] {
            assert_eq!(Role::from_engine(r.engine()), r);
        }
    }
}
