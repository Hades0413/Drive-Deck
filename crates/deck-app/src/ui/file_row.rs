//! Fila de la lista. `GtkListView` recicla las filas: solo existen widgets
//! para lo visible, así una carpeta con miles de archivos no dispara la memoria.

use deck_core::{Node, RemotePath};
use relm4::gtk::{self, prelude::*};
use relm4::typed_view::list::RelmListItem;

use crate::presentation;

#[derive(Debug, Clone)]
pub struct FileItem {
    pub node: Node,
    pub path: RemotePath,
}

#[derive(Debug)]
pub struct FileRowWidgets {
    icon: gtk::Image,
    name: gtk::Label,
    meta: gtk::Label,
    shared: gtk::Image,
}

impl RelmListItem for FileItem {
    type Root = gtk::Box;
    type Widgets = FileRowWidgets;

    fn setup(_item: &gtk::ListItem) -> (gtk::Box, FileRowWidgets) {
        let root = gtk::Box::builder()
            .spacing(12)
            .margin_top(6)
            .margin_bottom(6)
            .margin_start(12)
            .margin_end(12)
            .build();
        let icon = gtk::Image::builder()
            .pixel_size(32)
            .css_classes(["file-icon"])
            .build();
        let text = gtk::Box::new(gtk::Orientation::Vertical, 2);
        text.set_hexpand(true);
        text.set_valign(gtk::Align::Center);
        let name = gtk::Label::builder()
            .xalign(0.0)
            .ellipsize(gtk::pango::EllipsizeMode::Middle)
            .build();
        let meta = gtk::Label::builder()
            .xalign(0.0)
            .css_classes(["dim-label", "caption"])
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .build();
        text.append(&name);
        text.append(&meta);
        let shared = gtk::Image::builder()
            .icon_name("emblem-shared-symbolic")
            .tooltip_text("Compartido")
            .css_classes(["dim-label"])
            .build();
        root.append(&icon);
        root.append(&text);
        root.append(&shared);
        (
            root,
            FileRowWidgets {
                icon,
                name,
                meta,
                shared,
            },
        )
    }

    fn bind(&mut self, w: &mut FileRowWidgets, _root: &mut gtk::Box) {
        w.icon
            .set_icon_name(Some(presentation::icon_for(&self.node)));
        w.name.set_label(self.node.display_name());
        w.meta.set_label(&presentation::subtitle(&self.node));
        w.shared
            .set_visible(self.node.shared || self.node.shared_by_link);
    }
}
