//! `drive-deck-read-helper`: lee rutas protegidas y escribe un `tar` en stdout.
//! Ver el modelo de seguridad en `lib.rs`.

use std::os::unix::process::CommandExt;
use std::process::{Command, ExitCode};

fn main() -> ExitCode {
    // Solo a través de pkexec (que ya pidió la contraseña de administrador).
    if std::env::var_os("PKEXEC_UID").is_none() {
        eprintln!("{}", deck_helper::HelperError::NotViaPkexec);
        return ExitCode::from(2);
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    let relative = match deck_helper::validate(&args, |p| {
        std::fs::symlink_metadata(p)
            .ok()
            .map(|m| m.is_file() || m.is_dir() || m.file_type().is_symlink())
    }) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(2);
        }
    };
    // `exec` sustituye este proceso: no queda nada nuestro con privilegios.
    let err = Command::new(deck_helper::TAR)
        .args(deck_helper::tar_args(&relative))
        .env_clear()
        .env("LC_ALL", "C")
        .exec();
    eprintln!("no se pudo ejecutar tar: {err}");
    ExitCode::from(1)
}
