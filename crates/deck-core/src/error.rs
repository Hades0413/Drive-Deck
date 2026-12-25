//! Errores del dominio: lo que la interfaz necesita distinguir para reaccionar
//! (pedir login, ofrecer instalar el motor…), no los detalles del adaptador.

use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum DriveError {
    /// El motor (CLI oficial) no está instalado o no se puede ejecutar.
    #[error("el motor de Proton Drive no está instalado")]
    EngineMissing,
    /// No hay sesión iniciada o ha caducado.
    #[error("tienes que iniciar sesión")]
    AuthRequired,
    /// La ruta o el elemento no existe.
    #[error("no existe: {0}")]
    NotFound(String),
    /// Petición rechazada antes de llegar al motor (nombre vacío, ruta no válida…).
    #[error("{0}")]
    Invalid(String),
    /// La operación tardó más de lo permitido.
    #[error("la operación tardó demasiado")]
    Timeout,
    /// Error devuelto por el motor, con su mensaje.
    #[error("{0}")]
    Engine(String),
    /// El usuario la canceló.
    #[error("cancelado")]
    Cancelled,
    /// Error local (disco, permisos…).
    #[error("error local: {0}")]
    Io(String),
}

pub type DriveResult<T> = Result<T, DriveError>;

impl From<std::io::Error> for DriveError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e.to_string())
    }
}
