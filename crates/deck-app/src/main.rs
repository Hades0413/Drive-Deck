//! Drive Deck: cliente de escritorio GTK4 para Proton Drive.
//!
//! Capas: `deck-core` (dominio y puertos) ← `deck-cli` (adaptador del CLI
//! oficial) ← este binario (interfaz). Solo `services` conoce el adaptador.

mod local;
mod presentation;
mod services;
mod ui;

pub const APP_ID: &str = "io.github.hades0413.DriveDeck";

fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_env("DRIVE_DECK_LOG")
                .unwrap_or_else(|_| "warn".into()),
        )
        .init();

    // Copias temporales de sesiones anteriores (abrir y subidas protegidas).
    let _ = std::fs::remove_dir_all(services::Services::open_cache_dir());
    let _ = std::fs::remove_dir_all(local::staging_base());

    let app = relm4::RelmApp::new(APP_ID);
    relm4::set_global_css(include_str!("ui/style.css"));
    app.run::<ui::window::App>(services::Services::default());
}
