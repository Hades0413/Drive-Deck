//! Fila de la lista, en columnas (Nombre · Modificado · Tamaño). `GtkListView`
//! recicla las filas: solo existen widgets para lo visible, así una carpeta con
//! miles de archivos no dispara la memoria.

use std::cell::RefCell;
use std::rc::Rc;

use deck_core::{Node, RemotePath};
use relm4::gtk::{self, prelude::*};
use relm4::typed_view::list::RelmListItem;

use super::layout::{DATE_WIDTH, SIZE_WIDTH};
use crate::{presentation, thumbs};

#[derive(Debug, Clone)]
pub struct FileItem {
    pub node: Node,
    pub path: RemotePath,
}

#[derive(Debug)]
pub struct FileRowWidgets {
    icon: gtk::Image,
    name: gtk::Label,
    shared: gtk::Image,
    date: gtk::Label,
    size: gtk::Label,
    /// UID que muestra la fila ahora (las miniaturas llegan tarde).
    bound: Rc<RefCell<String>>,
}

fn column(width: i32, xalign: f32) -> gtk::Label {
    gtk::Label::builder()
        .xalign(xalign)
        .width_request(width)
        .css_classes(["dim-label", "numeric"])
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .build()
}

impl RelmListItem for FileItem {
    type Root = gtk::Box;
    type Widgets = FileRowWidgets;

    fn setup(_item: &gtk::ListItem) -> (gtk::Box, FileRowWidgets) {
        let root = gtk::Box::builder()
            .spacing(12)
            .margin_top(4)
            .margin_bottom(4)
            .margin_start(12)
            .margin_end(12)
            .build();
        let icon = gtk::Image::builder()
            .pixel_size(32)
            .css_classes(["file-icon"])
            .build();
        let name = gtk::Label::builder()
            .xalign(0.0)
            .hexpand(true)
            .ellipsize(gtk::pango::EllipsizeMode::Middle)
            .build();
        let shared = gtk::Image::builder()
            .icon_name("emblem-shared-symbolic")
            .tooltip_text("Compartido")
            .css_classes(["dim-label"])
            .build();
        let date = column(DATE_WIDTH, 0.0);
        let size = column(SIZE_WIDTH, 1.0);
        root.append(&icon);
        root.append(&name);
        root.append(&shared);
        root.append(&date);
        root.append(&size);
        (
            root,
            FileRowWidgets {
                icon,
                name,
                shared,
                date,
                size,
                bound: Rc::default(),
            },
        )
    }

    fn bind(&mut self, w: &mut FileRowWidgets, _root: &mut gtk::Box) {
        w.icon
            .set_icon_name(Some(presentation::icon_for(&self.node)));
        w.bound.replace(self.node.uid.clone());
        thumbs::attach(&self.node, &self.path, &w.icon, &w.bound);
        w.name.set_label(self.node.display_name());
        w.name.set_tooltip_text(Some(self.node.display_name()));
        w.shared
            .set_visible(self.node.shared || self.node.shared_by_link);
        w.date.set_label(&presentation::date_column(&self.node));
        w.size.set_label(&presentation::size_column(&self.node));
    }

    fn unbind(&mut self, w: &mut FileRowWidgets, _root: &mut gtk::Box) {
        w.bound.borrow_mut().clear();
        thumbs::detach(&self.node);
    }
}
