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

fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_env("DRIVE_DECK_LOG")
                .unwrap_or_else(|_| "warn".into()),
        )
        .init();

    let app = relm4::RelmApp::new(APP_ID).with_broker(&BROKER);
    let gapp = relm4::main_application();
    gapp.set_flags(gio::ApplicationFlags::HANDLES_OPEN);
    // `--version` se resuelve en el proceso lanzado, sin buscar ni activar la
    // instancia que ya esté abierta.
    gapp.add_main_option(
        "version",
        glib::Char::from(b'V'),
        glib::OptionFlags::NONE,
        glib::OptionArg::None,
        "Muestra la versión y sale",
        None,
    );
    gapp.connect_handle_local_options(|_, options| {
        if options.contains("version") {
            println!("Drive Deck {}", env!("CARGO_PKG_VERSION"));
            std::ops::ControlFlow::Break(glib::ExitCode::SUCCESS)
        } else {
            std::ops::ControlFlow::Continue(())
        }
    });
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
