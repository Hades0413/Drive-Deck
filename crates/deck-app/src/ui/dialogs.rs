//! Diálogos reutilizables (asíncronos: se esperan con `.await`).

use relm4::adw::{self, prelude::*};
use relm4::gtk::{self, gio};

/// Petición de texto: título, explicación opcional, botón y valor inicial.
#[derive(Debug, Default)]
pub struct TextRequest<'a> {
    pub heading: &'a str,
    pub body: Option<&'a str>,
    pub confirm: &'a str,
    pub initial: &'a str,
    pub placeholder: &'a str,
    /// Selecciona el nombre sin la extensión (para renombrar).
    pub select_stem: bool,
}

/// Pide un texto. `None` si se cancela, queda vacío o no cambia.
pub async fn ask_text(parent: &impl IsA<gtk::Widget>, req: TextRequest<'_>) -> Option<String> {
    let entry = gtk::Entry::builder()
        .text(req.initial)
        .placeholder_text(req.placeholder)
        .activates_default(true)
        .build();
    let dialog = adw::AlertDialog::new(Some(req.heading), req.body);
    dialog.add_responses(&[("cancel", "Cancelar"), ("ok", req.confirm)]);
    dialog.set_response_appearance("ok", adw::ResponseAppearance::Suggested);
    dialog.set_default_response(Some("ok"));
    dialog.set_close_response("cancel");
    dialog.set_extra_child(Some(&entry));
    let stem = if req.select_stem {
        req.initial
            .rfind('.')
            .filter(|&i| i > 0)
            .unwrap_or(req.initial.len())
    } else {
        req.initial.len()
    };
    entry.connect_realize(move |e| {
        e.grab_focus();
        e.select_region(0, i32::try_from(stem).unwrap_or(-1));
    });
    let response = dialog.choose_future(Some(parent)).await;
    let text = entry.text().trim().to_owned();
    (response == "ok" && !text.is_empty() && text != req.initial).then_some(text)
}

/// Pide un nombre (carpeta nueva o renombrar).
pub async fn ask_name(
    parent: &impl IsA<gtk::Widget>,
    heading: &str,
    confirm: &str,
    initial: &str,
) -> Option<String> {
    ask_text(
        parent,
        TextRequest {
            heading,
            confirm,
            initial,
            select_stem: true,
            ..Default::default()
        },
    )
    .await
}

/// Elige una opción de una lista (p. ej. el álbum de destino). `None` si se cancela.
pub async fn choose_item(
    parent: &impl IsA<gtk::Widget>,
    heading: &str,
    confirm: &str,
    items: &[String],
) -> Option<usize> {
    let labels: Vec<&str> = items.iter().map(String::as_str).collect();
    let dropdown = gtk::DropDown::from_strings(&labels);
    let dialog = adw::AlertDialog::new(Some(heading), None);
    dialog.add_responses(&[("cancel", "Cancelar"), ("ok", confirm)]);
    dialog.set_response_appearance("ok", adw::ResponseAppearance::Suggested);
    dialog.set_default_response(Some("ok"));
    dialog.set_close_response("cancel");
    dialog.set_extra_child(Some(&dropdown));
    let response = dialog.choose_future(Some(parent)).await;
    (response == "ok")
        .then(|| dropdown.selected() as usize)
        .filter(|i| *i < items.len())
}

/// Qué hacer con elementos que el usuario no puede leer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProtectedChoice {
    /// Pedir la contraseña y subir todo.
    Elevate,
    /// Subir solo lo que se puede leer.
    SkipProtected,
}

pub async fn ask_protected(
    parent: &impl IsA<gtk::Widget>,
    protected: &[std::path::PathBuf],
    has_readable: bool,
) -> Option<ProtectedChoice> {
    let mut names: Vec<String> = protected
        .iter()
        .take(4)
        .map(|p| format!("• {}", p.display()))
        .collect();
    if protected.len() > 4 {
        names.push(format!("• y {} más", protected.len() - 4));
    }
    let body = format!(
        "{}\n\n{}\n\nDrive Deck puede leerlos con permiso de administrador: se te pedirá la contraseña \
         del equipo, solo se leen (no se modifica nada) y la copia temporal se borra al terminar.",
        if protected.len() == 1 {
            "Este elemento está protegido y tu usuario no puede leerlo:"
        } else {
            "Estos elementos están protegidos y tu usuario no puede leerlos:"
        },
        names.join("\n")
    );
    let dialog = adw::AlertDialog::new(Some("Archivos protegidos"), Some(&body));
    dialog.add_response("cancel", "Cancelar");
    if has_readable {
        dialog.add_response("skip", "Subir solo el resto");
    }
    dialog.add_response("elevate", "Usar contraseña");
    dialog.set_response_appearance("elevate", adw::ResponseAppearance::Suggested);
    dialog.set_default_response(Some("elevate"));
    dialog.set_close_response("cancel");
    match dialog.choose_future(Some(parent)).await.as_str() {
        "elevate" => Some(ProtectedChoice::Elevate),
        "skip" => Some(ProtectedChoice::SkipProtected),
        _ => None,
    }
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

/// Cierra un diálogo al terminar el clic en curso: cerrarlo dentro del propio
/// clic deja a GTK con un botón «pulsado» que bloquea el siguiente.
pub fn close_later(dialog: &adw::Dialog) {
    let dialog = dialog.clone();
    gtk::glib::idle_add_local_once(move || {
        dialog.close();
    });
}
