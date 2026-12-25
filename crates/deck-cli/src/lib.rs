//! Adaptador: implementa los puertos de `deck-core` con el CLI oficial de
//! Proton Drive (`proton-drive … --json`).
//!
//! - [`runner`]: ejecuta el binario (sin shell, con tiempo máximo y en serie).
//! - [`args`]: construye los argumentos de cada operación.
//! - [`json`]: traduce la salida JSON del CLI al dominio.
//! - [`engine`]: [`ProtonCli`], la implementación de los puertos.
//! - [`installer`]: instala y actualiza el CLI verificando su SHA-512 oficial.

pub mod args;
pub mod engine;
pub mod installer;
pub mod json;
pub mod runner;

pub use engine::ProtonCli;
pub use installer::{CliInstaller, CliRelease};
