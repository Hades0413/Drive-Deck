//! Diálogos reutilizables (asíncronos: se esperan con `.await`).

use relm4::adw::{self, prelude::*};
use relm4::gtk::{self, gio};

/// Pide un nombre. `None` si se cancela o se deja igual.
pub async fn ask_name(
    parent: &impl IsA<gtk::Widget>,
    heading: &str,
    confirm: &str,
    initial: &str,
) -> Option<String> {
    let entry = gtk::Entry::builder()
        .text(initial)
        .activates_default(true)
        .build();
    let dialog = adw::AlertDialog::new(Some(heading), None);
    dialog.add_responses(&[("cancel", "Cancelar"), ("ok", confirm)]);
    dialog.set_response_appearance("ok", adw::ResponseAppearance::Suggested);
    dialog.set_default_response(Some("ok"));
    dialog.set_close_response("cancel");
    dialog.set_extra_child(Some(&entry));
    // Selecciona el nombre sin la extensión, como hacen los exploradores.
    let stem = initial
        .rfind('.')
        .filter(|&i| i > 0)
        .unwrap_or(initial.len());
    entry.connect_realize(move |e| {
        e.grab_focus();
        e.select_region(0, i32::try_from(stem).unwrap_or(-1));
    });
    let response = dialog.choose_future(Some(parent)).await;
    let text = entry.text().trim().to_owned();
    (response == "ok" && !text.is_empty() && text != initial).then_some(text)
}

/// Pide confirmación. `destructive` pinta el botón en rojo.
pub async fn confirm(
    parent: &impl IsA<gtk::Widget>,
    heading: &str,
    body: &str,
    action: &str,
    destructive: bool,
) -> bool {
    let dialog = adw::AlertDialog::new(Some(heading), Some(body));
    dialog.add_responses(&[("cancel", "Cancelar"), ("ok", action)]);
    dialog.set_response_appearance(
        "ok",
        if destructive {
            adw::ResponseAppearance::Destructive
        } else {
            adw::ResponseAppearance::Suggested
        },
    );
    dialog.set_default_response(Some("cancel"));
    dialog.set_close_response("cancel");
    dialog.choose_future(Some(parent)).await == "ok"
}

/// Qué hacer si al subir ya existen elementos con el mismo nombre.
pub async fn choose_conflict(
    parent: &impl IsA<gtk::Widget>,
    clashes: usize,
) -> Option<deck_core::ConflictPolicy> {
    use deck_core::ConflictPolicy;
    let body = if clashes == 1 {
        "Ya hay un elemento con el mismo nombre en esta carpeta.".to_owned()
    } else {
        format!("Ya hay {clashes} elementos con el mismo nombre en esta carpeta.")
    };
    let dialog = adw::AlertDialog::new(Some("¿Qué hacemos con los repetidos?"), Some(&body));
    dialog.add_responses(&[
        ("cancel", "Cancelar"),
        ("skip", "Omitirlos"),
        ("rename", "Conservar ambos"),
        ("replace", "Nueva versión"),
    ]);
    dialog.set_response_appearance("replace", adw::ResponseAppearance::Suggested);
    dialog.set_default_response(Some("replace"));
    dialog.set_close_response("cancel");
    match dialog.choose_future(Some(parent)).await.as_str() {
        "skip" => Some(ConflictPolicy::Skip),
        "rename" => Some(ConflictPolicy::Rename),
        "replace" => Some(ConflictPolicy::Replace),
        _ => None,
    }
}

/// Selector de archivos o carpetas locales para subir.
pub async fn pick_files(parent: &gtk::Window, folders: bool) -> Vec<std::path::PathBuf> {
    let dialog = gtk::FileDialog::builder()
        .title(if folders {
            "Subir carpetas"
        } else {
            "Subir archivos"
        })
        .accept_label("Subir")
        .modal(true)
        .build();
    let picked = if folders {
        dialog.select_multiple_folders_future(Some(parent)).await
    } else {
        dialog.open_multiple_future(Some(parent)).await
    };
    picked.map(|model| paths(&model)).unwrap_or_default()
}

/// Selector de la carpeta local donde descargar.
pub async fn pick_folder(
    parent: &gtk::Window,
    initial: &std::path::Path,
) -> Option<std::path::PathBuf> {
    let dialog = gtk::FileDialog::builder()
        .title("Descargar en…")
        .accept_label("Descargar aquí")
        .initial_folder(&gio::File::for_path(initial))
        .modal(true)
        .build();
    dialog.select_folder_future(Some(parent)).await.ok()?.path()
}

/// Rutas locales de una lista de `GFile` (descarta las que no son locales).
pub fn paths(model: &gio::ListModel) -> Vec<std::path::PathBuf> {
    (0..model.n_items())
        .filter_map(|i| model.item(i)?.downcast::<gio::File>().ok()?.path())
        .collect()
}
