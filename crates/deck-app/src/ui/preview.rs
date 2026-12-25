//! Vista previa rápida (barra espaciadora): imágenes y texto dentro de la app,
//! sin abrir otro programa. El resto se abre con la aplicación predeterminada.

use std::path::Path;

use deck_core::Node;
use relm4::adw::{self, prelude::*};
use relm4::gtk::{self, gio};

/// Hasta aquí se previsualiza dentro (más grande: se abre con otra app).
pub const MAX_BYTES: u64 = 25 * 1024 * 1024;
/// Del texto solo se muestra el principio: abrir 25 MB en un TextView pesa.
const MAX_TEXT: usize = 512 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Image,
    Text,
}

/// ¿Se puede previsualizar dentro de la app?
pub fn kind_of(node: &Node) -> Option<Kind> {
    if node.kind.is_container() || node.size.is_some_and(|s| s > MAX_BYTES) {
        return None;
    }
    let mime = node.media_type.as_deref().unwrap_or("");
    let ext = node.extension().unwrap_or_default().to_ascii_lowercase();
    const TEXT_EXT: [&str; 14] = [
        "txt", "md", "json", "toml", "yaml", "yml", "csv", "log", "rs", "py", "sh", "xml", "ini",
        "conf",
    ];
    const IMAGE_EXT: [&str; 7] = ["png", "jpg", "jpeg", "gif", "webp", "svg", "bmp"];
    if mime.starts_with("image/") || IMAGE_EXT.contains(&ext.as_str()) {
        Some(Kind::Image)
    } else if mime.starts_with("text/")
        || mime.ends_with("json")
        || mime.ends_with("xml")
        || TEXT_EXT.contains(&ext.as_str())
    {
        Some(Kind::Text)
    } else {
        None
    }
}

/// Muestra `file` (ya descargado) en un diálogo; «Abrir» lo pasa a la app
/// predeterminada.
pub fn show(parent: &impl IsA<gtk::Widget>, name: &str, file: &Path, kind: Kind) {
    let body: gtk::Widget = match kind {
        Kind::Image => gtk::Picture::builder()
            .file(&gio::File::for_path(file))
            .content_fit(gtk::ContentFit::Contain)
            .can_shrink(true)
            .hexpand(true)
            .vexpand(true)
            .build()
            .upcast(),
        Kind::Text => {
            let mut bytes = std::fs::read(file).unwrap_or_default();
            let cut = bytes.len() > MAX_TEXT;
            bytes.truncate(MAX_TEXT);
            let mut text = String::from_utf8_lossy(&bytes).into_owned();
            if cut {
                text.push_str("\n\n… (vista previa recortada)");
            }
            let view = gtk::TextView::builder()
                .editable(false)
                .cursor_visible(false)
                .monospace(true)
                .wrap_mode(gtk::WrapMode::WordChar)
                .top_margin(12)
                .bottom_margin(12)
                .left_margin(12)
                .right_margin(12)
                .build();
            view.buffer().set_text(&text);
            gtk::ScrolledWindow::builder()
                .child(&view)
                .vexpand(true)
                .build()
                .upcast()
        }
    };
    let open = gtk::Button::builder()
        .label("Abrir")
        .css_classes(["suggested-action"])
        .build();
    let header = adw::HeaderBar::new();
    header.pack_start(&open);
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&header);
    toolbar.set_content(Some(&body));
    let dialog = adw::Dialog::builder()
        .title(name)
        .content_width(860)
        .content_height(620)
        .child(&toolbar)
        .build();
    let (file, d) = (file.to_path_buf(), dialog.clone());
    open.connect_clicked(move |b| {
        let launcher = gtk::FileLauncher::new(Some(&gio::File::for_path(&file)));
        let window = b.root().and_downcast::<gtk::Window>();
        launcher.launch(window.as_ref(), gio::Cancellable::NONE, |_| {});
        d.close();
    });
    dialog.present(Some(parent));
}

#[cfg(test)]
mod tests {
    use super::*;
    use deck_core::NodeKind;

    fn node(name: &str, mime: Option<&str>, size: u64) -> Node {
        Node {
            uid: "v~x".into(),
            parent_uid: None,
            name: Some(name.into()),
            kind: NodeKind::File,
            media_type: mime.map(Into::into),
            size: Some(size),
            modified: None,
            created: None,
            shared: false,
            shared_by_link: false,
            trashed: None,
        }
    }

    #[test]
    fn decides_what_to_preview() {
        assert_eq!(kind_of(&node("a.png", None, 10)), Some(Kind::Image));
        assert_eq!(
            kind_of(&node("x", Some("image/jpeg"), 10)),
            Some(Kind::Image)
        );
        assert_eq!(kind_of(&node("notas.md", None, 10)), Some(Kind::Text));
        assert_eq!(
            kind_of(&node("d.json", Some("application/json"), 10)),
            Some(Kind::Text)
        );
        assert_eq!(kind_of(&node("v.mp4", Some("video/mp4"), 10)), None);
        assert_eq!(kind_of(&node("big.png", None, MAX_BYTES + 1)), None);
    }
}
