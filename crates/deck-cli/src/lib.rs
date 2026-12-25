//! Adaptador: implementa los puertos de `deck-core` con el CLI oficial de
//! Proton Drive (`proton-drive … --json`).
//!
//! - [`runner`]: ejecuta el binario (sin shell, con tiempo máximo y en serie).
//! - [`session`]: mantiene abierto el shell interactivo del CLI para las operaciones rápidas.
//! - [`args`]: construye los argumentos de cada operación.
//! - [`proc_io`]: progreso de las transferencias leído del kernel.
//! - [`json`]: traduce la salida JSON del CLI al dominio.
//! - [`engine`]: [`ProtonCli`], la implementación de los puertos.
//! - [`installer`]: instala y actualiza el CLI verificando su SHA-512 oficial.

pub mod args;
pub mod engine;
pub mod installer;
pub mod json;
pub mod proc_io;
pub mod runner;
pub mod session;

pub use engine::ProtonCli;
pub use installer::{CliInstaller, CliRelease};
