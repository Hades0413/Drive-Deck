//! Panel de transferencias (esquina inferior derecha, como en la web):
//! subidas y descargas en curso, hechas o con error, con «Compartir» al
//! terminar una subida de un solo elemento.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use deck_core::{DriveError, Outcome, RemotePath};
use relm4::gtk::{self, prelude::*};

#[derive(Debug)]
struct Row {
    id: u64,
    widget: gtk::ListBoxRow,
    state: gtk::Stack,
    detail: gtk::Label,
    share: gtk::Button,
    can_share: bool,
    done: bool,
}

/// Acción de «Compartir», fijada después de construir el panel.
type ShareHandler = Rc<RefCell<Option<Box<dyn Fn(RemotePath)>>>>;

#[derive(Clone)]
pub struct TransfersPanel {
    root: gtk::Revealer,
    title: gtk::Label,
    subtitle: gtk::Label,
    progress: gtk::ProgressBar,
    list: gtk::ListBox,
    list_revealer: gtk::Revealer,
    rows: Rc<RefCell<Vec<Row>>>,
    pulsing: Rc<Cell<bool>>,
    on_share: ShareHandler,
}

impl std::fmt::Debug for TransfersPanel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TransfersPanel")
            .field("rows", &self.rows.borrow().len())
            .finish_non_exhaustive()
    }
}

impl TransfersPanel {
    pub fn new() -> Self {
        let title = gtk::Label::builder()
            .xalign(0.0)
            .css_classes(["heading"])
            .build();
        let subtitle = gtk::Label::builder()
            .xalign(0.0)
            .css_classes(["dim-label", "caption"])
            .build();
        let titles = gtk::Box::new(gtk::Orientation::Vertical, 2);
        titles.set_hexpand(true);
        titles.append(&title);
        titles.append(&subtitle);
        let collapse = gtk::ToggleButton::builder()
            .icon_name("pan-down-symbolic")
            .tooltip_text("Plegar")
            .css_classes(["flat", "circular"])
            .build();
        let close = gtk::Button::builder()
            .icon_name("window-close-symbolic")
            .tooltip_text("Cerrar (las transferencias en curso siguen)")
            .css_classes(["flat", "circular"])
            .build();
        let header = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        header.append(&titles);
        header.append(&collapse);
        header.append(&close);
        let progress = gtk::ProgressBar::builder().margin_top(8).build();
        let list = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .css_classes(["boxed-list"])
            .build();
        let scroller = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .propagate_natural_height(true)
            .max_content_height(260)
            .child(&list)
            .margin_top(10)
            .build();
        let list_revealer = gtk::Revealer::builder()
            .reveal_child(true)
            .child(&scroller)
            .build();
        let card = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .css_classes(["card", "transfers-panel"])
            .width_request(360)
            .build();
        let inner = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .margin_top(12)
            .margin_bottom(12)
            .margin_start(14)
            .margin_end(14)
            .build();
        inner.append(&header);
        inner.append(&progress);
        inner.append(&list_revealer);
        card.append(&inner);
        let root = gtk::Revealer::builder()
            .transition_type(gtk::RevealerTransitionType::SlideUp)
            .halign(gtk::Align::End)
            .valign(gtk::Align::End)
            .margin_end(18)
            .margin_bottom(18)
            .margin_start(18)
            .child(&card)
            .build();

        let panel = Self {
            root,
            title,
            subtitle,
            progress,
            list,
            list_revealer,
            rows: Rc::new(RefCell::new(Vec::new())),
            pulsing: Rc::new(Cell::new(false)),
            on_share: Rc::new(RefCell::new(None)),
        };
        let revealer = panel.list_revealer.clone();
        collapse.connect_toggled(move |b| {
            revealer.set_reveal_child(!b.is_active());
            b.set_icon_name(if b.is_active() {
                "pan-up-symbolic"
            } else {
                "pan-down-symbolic"
            });
        });
        let me = panel.clone();
        close.connect_clicked(move |_| me.dismiss());
        panel
    }

    pub fn widget(&self) -> &gtk::Revealer {
        &self.root
    }

    /// Qué hacer al pulsar «Compartir» (crear el enlace público).
    pub fn connect_share(&self, f: impl Fn(RemotePath) + 'static) {
        *self.on_share.borrow_mut() = Some(Box::new(f));
    }

    /// Nueva transferencia. `share` = elemento resultante si se podrá compartir.
    pub fn start(&self, id: u64, title: &str, share: Option<RemotePath>) {
        let state = gtk::Stack::new();
        state.add_named(&gtk::Spinner::builder().spinning(true).build(), Some("run"));
        state.add_named(
            &gtk::Image::builder()
                .icon_name("emblem-ok-symbolic")
                .css_classes(["success"])
                .build(),
            Some("ok"),
        );
        state.add_named(
            &gtk::Image::builder()
                .icon_name("dialog-warning-symbolic")
                .css_classes(["warning"])
                .build(),
            Some("warn"),
        );
        state.add_named(
            &gtk::Image::builder()
                .icon_name("dialog-error-symbolic")
                .css_classes(["error"])
                .build(),
            Some("error"),
        );
        state.set_visible_child_name("run");
        let name = gtk::Label::builder()
            .label(title)
            .xalign(0.0)
            .ellipsize(gtk::pango::EllipsizeMode::Middle)
            .build();
        let detail = gtk::Label::builder()
            .label("En curso…")
            .xalign(0.0)
            .wrap(true)
            .css_classes(["dim-label", "caption"])
            .build();
        let texts = gtk::Box::new(gtk::Orientation::Vertical, 2);
        texts.set_hexpand(true);
        texts.append(&name);
        texts.append(&detail);
        let share_button = gtk::Button::builder()
            .label("Compartir")
            .visible(false)
            .valign(gtk::Align::Center)
            .build();
        let can_share = share.is_some();
        if let Some(path) = share {
            let on_share = Rc::clone(&self.on_share);
            share_button.connect_clicked(move |_| {
                if let Some(f) = on_share.borrow().as_ref() {
                    f(path.clone());
                }
            });
        }
        let line = gtk::Box::builder()
            .spacing(10)
            .margin_top(8)
            .margin_bottom(8)
            .margin_start(10)
            .margin_end(10)
            .build();
        line.append(&state);
        line.append(&texts);
        line.append(&share_button);
        let widget = gtk::ListBoxRow::builder()
            .child(&line)
            .activatable(false)
            .build();
        self.list.prepend(&widget);
        self.rows.borrow_mut().push(Row {
            id,
            widget,
            state,
            detail,
            share: share_button,
            can_share,
            done: false,
        });
        self.list_revealer.set_reveal_child(true);
        self.root.set_reveal_child(true);
        self.refresh_header();
    }

    pub fn finish(&self, id: u64, result: Result<&Outcome, &DriveError>) {
        {
            let mut rows = self.rows.borrow_mut();
            let Some(row) = rows.iter_mut().find(|r| r.id == id) else {
                return;
            };
            row.done = true;
            match result {
                Ok(o) => {
                    row.state
                        .set_visible_child_name(if o.partial_failure { "warn" } else { "ok" });
                    row.detail.set_label(&o.message);
                    row.share.set_visible(row.can_share && !o.partial_failure);
                }
                Err(e) => {
                    row.state.set_visible_child_name("error");
                    row.detail.set_label(&e.to_string());
                }
            }
        }
        self.refresh_header();
    }

    /// Cierra el panel y olvida lo terminado (lo que sigue en curso se queda).
    pub fn dismiss(&self) {
        let mut rows = self.rows.borrow_mut();
        rows.retain(|r| {
            if r.done {
                self.list.remove(&r.widget);
            }
            !r.done
        });
        let empty = rows.is_empty();
        drop(rows);
        if empty {
            self.root.set_reveal_child(false);
        } else {
            self.refresh_header();
        }
    }

    fn refresh_header(&self) {
        let rows = self.rows.borrow();
        let total = rows.len();
        let done = rows.iter().filter(|r| r.done).count();
        let running = total - done;
        if running > 0 {
            self.title.set_label(&format!(
                "{} transferencia{} en curso",
                running,
                if running == 1 { "" } else { "s" }
            ));
            // El CLI no informa del avance: barra en movimiento mientras haya
            // algo en curso (un solo temporizador, que se para solo).
            if !self.pulsing.replace(true) {
                let (bar, rows, pulsing) = (
                    self.progress.clone(),
                    Rc::clone(&self.rows),
                    Rc::clone(&self.pulsing),
                );
                gtk::glib::timeout_add_local(std::time::Duration::from_millis(120), move || {
                    let busy = rows.borrow().iter().any(|r| !r.done);
                    if busy {
                        bar.pulse();
                    } else {
                        bar.set_fraction(1.0);
                        pulsing.set(false);
                    }
                    gtk::glib::ControlFlow::from(busy)
                });
            }
        } else {
            self.title.set_label("Hecho");
            self.progress.set_fraction(1.0);
        }
        self.subtitle.set_label(&format!(
            "{done} de {total} transferencia{} completada{}",
            if total == 1 { "" } else { "s" },
            if total == 1 { "" } else { "s" }
        ));
    }
}

impl Default for TransfersPanel {
    fn default() -> Self {
        Self::new()
    }
}
