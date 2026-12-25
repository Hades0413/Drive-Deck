//! Página informativa reutilizable (icono, título, texto y contenido extra):
//! bienvenida, inicio de sesión, errores y carpetas vacías.
//!
//! Los anchos de texto son explícitos para que el diseño no dependa de cómo
//! mida el contenedor (con `AdwStatusPage` los textos se partían a la anchura
//! del botón).

use relm4::gtk::{self, prelude::*};

#[derive(Debug, Clone)]
pub struct InfoPage {
    root: gtk::ScrolledWindow,
    icon: gtk::Image,
    title: gtk::Label,
    description: gtk::Label,
}

impl InfoPage {
    pub fn new(icon: &str, title: &str, extra: Option<&gtk::Widget>) -> Self {
        let icon = gtk::Image::builder()
            .icon_name(icon)
            .pixel_size(112)
            .css_classes(["dim-label"])
            .margin_bottom(12)
            .build();
        let title = gtk::Label::builder()
            .label(title)
            .wrap(true)
            .justify(gtk::Justification::Center)
            .width_chars(20)
            .max_width_chars(36)
            .css_classes(["title-1"])
            .build();
        let description = gtk::Label::builder()
            .wrap(true)
            .justify(gtk::Justification::Center)
            .width_chars(36)
            .max_width_chars(60)
            .css_classes(["body", "dim-label"])
            .build();
        let column = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(12)
            .halign(gtk::Align::Center)
            .valign(gtk::Align::Center)
            .margin_top(36)
            .margin_bottom(36)
            .margin_start(24)
            .margin_end(24)
            .build();
        column.append(&icon);
        column.append(&title);
        column.append(&description);
        if let Some(extra) = extra {
            extra.set_margin_top(18);
            column.append(extra);
        }
        let root = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .hexpand(true)
            .vexpand(true)
            .child(&column)
            .build();
        Self {
            root,
            icon,
            title,
            description,
        }
    }

    pub fn widget(&self) -> &gtk::ScrolledWindow {
        &self.root
    }

    pub fn set(&self, icon: &str, title: &str, description: &str) {
        self.icon.set_icon_name(Some(icon));
        self.title.set_label(title);
        self.description.set_label(description);
        self.description.set_visible(!description.is_empty());
    }
}
