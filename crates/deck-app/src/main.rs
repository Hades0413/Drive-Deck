//! Drive Deck: cliente de escritorio GTK4 para Proton Drive.
//!
//! Capas: `deck-core` (dominio y puertos) ← `deck-cli` (adaptador del CLI
//! oficial) ← este binario (interfaz). Solo `services` conoce el adaptador.

mod fsutil;
mod local;
mod presentation;
mod services;
mod settings;
mod store;
mod thumbs;
mod ui;

pub const APP_ID: &str = "io.github.hades0413.DriveDeck";

use relm4::gtk::{gio, glib, prelude::*};

/// Mensajes que llegan de fuera de la ventana (otra instancia, el gestor de
/// archivos): `drive-deck archivo…` sube esos archivos en la app ya abierta.
static BROKER: relm4::MessageBroker<ui::window::Msg> = relm4::MessageBroker::new();

/// `--version` / `-V` antes de `--`: se atiende antes de iniciar GTK, así funciona
/// sin entorno gráfico y sin activar la instancia que ya esté abierta.
fn wants_version(args: impl IntoIterator<Item = std::ffi::OsString>) -> bool {
    args.into_iter()
        .skip(1)
        .take_while(|a| a != "--")
        .any(|a| a == "--version" || a == "-V")
}

fn main() {
    if wants_version(std::env::args_os()) {
        println!("Drive Deck {}", env!("CARGO_PKG_VERSION"));
        return;
    }

    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_env("DRIVE_DECK_LOG")
                .unwrap_or_else(|_| "warn".into()),
        )
        .init();

    let app = relm4::RelmApp::new(APP_ID).with_broker(&BROKER);
    let gapp = relm4::main_application();
    gapp.set_flags(gio::ApplicationFlags::HANDLES_OPEN);
    // Solo para que `--help` la liste: se resuelve antes, en `wants_version`.
    gapp.add_main_option(
        "version",
        glib::Char::from(b'V'),
        glib::OptionFlags::NONE,
        glib::OptionArg::None,
        "Muestra la versión y sale",
        None,
    );
    // Solo la instancia principal recibe esto; una segunda ejecución entrega
    // los archivos y termina sin tocar nada más.
    gapp.connect_open(|app, files, _hint| {
        let paths: Vec<_> = files
            .iter()
            .filter_map(gio::prelude::FileExt::path)
            .collect();
        BROKER.send(ui::window::Msg::FromSystem(paths));
        if let Some(window) = app.windows().first() {
            window.present();
        }
    });
    relm4::set_global_css(include_str!("ui/style.css"));
    app.run::<ui::window::App>(services::Services::default());
}

#[cfg(test)]
mod tests {
    use super::wants_version;

    fn args(list: &[&str]) -> Vec<std::ffi::OsString> {
        list.iter().map(Into::into).collect()
    }

    #[test]
    fn detecta_version_antes_de_doble_guion() {
        assert!(wants_version(args(&["drive-deck", "--version"])));
        assert!(wants_version(args(&["drive-deck", "-V"])));
        assert!(!wants_version(args(&["drive-deck"])));
        assert!(!wants_version(args(&["drive-deck", "--", "--version"])));
        // El nombre del programa nunca cuenta como opción
        assert!(!wants_version(args(&["-V", "nota.md"])));
    }
}
