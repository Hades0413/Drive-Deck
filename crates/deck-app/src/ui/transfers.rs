//! Panel de transferencias (esquina inferior derecha, como en la web):
//! subidas y descargas con su progreso real, velocidad y tiempo restante;
//! se pueden cancelar, y al terminar una subida de un solo elemento ofrece
//! «Compartir».
//!
//! Sin temporizadores propios salvo uno para las transferencias de tamaño
//! desconocido, que se para solo: el resto se redibuja cuando llega progreso.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Instant;

use deck_core::transfer::Throughput;
use deck_core::{DriveError, Outcome, RemotePath, format};
use relm4::gtk::{self, prelude::*};

#[derive(Debug)]
struct Row {
    id: u64,
    widget: gtk::ListBoxRow,
    state: gtk::Stack,
    bar: gtk::ProgressBar,
    detail: gtk::Label,
    share: gtk::Button,
    cancel: gtk::Button,
    can_share: bool,
    done: bool,
    total: Option<u64>,
    bytes: u64,
    speed: Throughput,
}

impl Row {
    fn fraction(&self) -> Option<f64> {
        // Hasta terminar no se llega al 100 %: la cifra del kernel incluye
        // algo de sobrecoste (cifrado, registro) y se ajusta al final.
        let total = self.total.filter(|t| *t > 0)?;
        Some((self.bytes as f64 / total as f64).min(0.99))
    }
}

/// Acción asociada a una transferencia (compartir, cancelar), fijada después.
type Handler<T> = Rc<RefCell<Option<Box<dyn Fn(T)>>>>;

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
    started: Instant,
    on_share: Handler<RemotePath>,
    on_cancel: Handler<u64>,
}

impl std::fmt::Debug for TransfersPanel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TransfersPanel")
            .field("rows", &self.rows.borrow().len())
            .finish_non_exhaustive()
    }
}

fn icon(name: &str, class: &str) -> gtk::Image {
    gtk::Image::builder()
        .icon_name(name)
        .css_classes([class])
        .build()
}

impl TransfersPanel {
    pub fn new() -> Self {
        let title = gtk::Label::builder()
            .xalign(0.0)
            .css_classes(["heading"])
            .build();
        let subtitle = gtk::Label::builder()
            .xalign(0.0)
            .css_classes(["dim-label", "caption", "numeric"])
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
            .max_content_height(300)
            .child(&list)
            .margin_top(10)
            .build();
        let list_revealer = gtk::Revealer::builder()
            .reveal_child(true)
            .child(&scroller)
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
        let card = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .css_classes(["card", "transfers-panel"])
            .width_request(380)
            .build();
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
            started: Instant::now(),
            on_share: Rc::new(RefCell::new(None)),
            on_cancel: Rc::new(RefCell::new(None)),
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

    /// Qué hacer al pulsar «Cancelar» en una transferencia en curso.
    pub fn connect_cancel(&self, f: impl Fn(u64) + 'static) {
        *self.on_cancel.borrow_mut() = Some(Box::new(f));
    }

    /// Nueva transferencia. `total` = bytes previstos (si se conocen); `share`
    /// = elemento resultante si se podrá compartir al terminar.
    pub fn start(&self, id: u64, title: &str, total: Option<u64>, share: Option<RemotePath>) {
        let state = gtk::Stack::new();
        state.add_named(
            &icon("emblem-synchronizing-symbolic", "accent"),
            Some("run"),
        );
        state.add_named(&icon("emblem-ok-symbolic", "success"), Some("ok"));
        state.add_named(&icon("dialog-warning-symbolic", "warning"), Some("warn"));
        state.add_named(&icon("dialog-error-symbolic", "error"), Some("error"));
        state.add_named(
            &icon("process-stop-symbolic", "dim-label"),
            Some("cancelled"),
        );
        state.set_visible_child_name("run");
        let name = gtk::Label::builder()
            .label(title)
            .xalign(0.0)
            .ellipsize(gtk::pango::EllipsizeMode::Middle)
            .build();
        let bar = gtk::ProgressBar::builder().margin_top(4).build();
        let detail = gtk::Label::builder()
            .label(total.map_or_else(
                || "En curso…".to_owned(),
                |t| format!("0 B de {}", format::size(t)),
            ))
            .xalign(0.0)
            .wrap(true)
            .css_classes(["dim-label", "caption", "numeric"])
            .build();
        let texts = gtk::Box::new(gtk::Orientation::Vertical, 2);
        texts.set_hexpand(true);
        texts.append(&name);
        texts.append(&bar);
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
        let cancel = gtk::Button::builder()
            .icon_name("process-stop-symbolic")
            .tooltip_text("Cancelar")
            .valign(gtk::Align::Center)
            .css_classes(["flat", "circular"])
            .build();
        let on_cancel = Rc::clone(&self.on_cancel);
        cancel.connect_clicked(move |b| {
            b.set_sensitive(false);
            if let Some(f) = on_cancel.borrow().as_ref() {
                f(id);
            }
        });
        let line = gtk::Box::builder()
            .spacing(10)
            .margin_top(8)
            .margin_bottom(8)
            .margin_start(10)
            .margin_end(6)
            .build();
        line.append(&state);
        line.append(&texts);
        line.append(&share_button);
        line.append(&cancel);
        let widget = gtk::ListBoxRow::builder()
            .child(&line)
            .activatable(false)
            .build();
        self.list.prepend(&widget);
        self.rows.borrow_mut().push(Row {
            id,
            widget,
            state,
            bar,
            detail,
            share: share_button,
            cancel,
            can_share,
            done: false,
            total,
            bytes: 0,
            speed: Throughput::default(),
        });
        self.list_revealer.set_reveal_child(true);
        self.root.set_reveal_child(true);
        self.refresh_header();
    }

    /// Bytes que lleva la transferencia `id` (llega cada medio segundo).
    pub fn progress(&self, id: u64, bytes: u64) {
        {
            let t = self.started.elapsed().as_secs_f64();
            let mut rows = self.rows.borrow_mut();
            let Some(row) = rows.iter_mut().find(|r| r.id == id && !r.done) else {
                return;
            };
            row.bytes = bytes;
            let rate = row.speed.sample(t, bytes);
            let mut text = match row.total {
                Some(total) => format!(
                    "{} de {}",
                    format::size(bytes.min(total)),
                    format::size(total)
                ),
                None => format::size(bytes),
            };
            if rate >= 1.0 {
                text.push_str(&format!(" · {}/s", format::size(rate as u64)));
            }
            if let Some(eta) = row.total.and_then(|total| row.speed.eta(bytes, total)) {
                text.push_str(&format!(" · quedan {}", format::duration(eta)));
            }
            row.detail.set_label(&text);
            if let Some(f) = row.fraction() {
                row.bar.set_fraction(f);
            }
        }
        self.refresh_header();
    }

    /// Total previsto conocido tarde (p. ej. tras copiar lo protegido).
    pub fn set_total(&self, id: u64, total: u64) {
        if let Some(row) = self.rows.borrow_mut().iter_mut().find(|r| r.id == id) {
            row.total = Some(total);
        }
        self.refresh_header();
    }

    pub fn finish(&self, id: u64, result: Result<&Outcome, &DriveError>) {
        {
            let mut rows = self.rows.borrow_mut();
            let Some(row) = rows.iter_mut().find(|r| r.id == id) else {
                return;
            };
            row.done = true;
            row.cancel.set_visible(false);
            row.bar.set_visible(false);
            match result {
                Ok(o) => {
                    row.state
                        .set_visible_child_name(if o.partial_failure { "warn" } else { "ok" });
                    row.detail.set_label(&o.message);
                    row.share.set_visible(row.can_share && !o.partial_failure);
                }
                Err(DriveError::Cancelled) => {
                    row.state.set_visible_child_name("cancelled");
                    row.detail.set_label("Cancelada");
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
        let running: Vec<&Row> = rows.iter().filter(|r| !r.done).collect();
        if running.is_empty() {
            self.title.set_label("Hecho");
            self.progress.set_fraction(1.0);
        } else {
            self.title.set_label(&format!(
                "{} transferencia{} en curso",
                running.len(),
                if running.len() == 1 { "" } else { "s" }
            ));
            // Progreso global: suma de lo que tiene tamaño conocido.
            let (sent, expected) = running
                .iter()
                .filter_map(|r| Some((r.bytes.min(r.total?), r.total?)))
                .fold((0u64, 0u64), |(a, b), (s, t)| (a + s, b + t));
            if expected > 0 {
                self.progress
                    .set_fraction((sent as f64 / expected as f64).min(0.99));
            }
            let unknown = running.iter().any(|r| r.total.is_none());
            if unknown || expected == 0 {
                self.pulse_while_unknown();
            }
        }
        self.subtitle.set_label(&format!(
            "{done} de {total} transferencia{} completada{}",
            if total == 1 { "" } else { "s" },
            if total == 1 { "" } else { "s" }
        ));
    }

    /// Barras en movimiento solo para lo que no tiene tamaño conocido; un único
    /// temporizador que se para en cuanto no queda nada así.
    fn pulse_while_unknown(&self) {
        if self.pulsing.replace(true) {
            return;
        }
        let (bar, rows, pulsing) = (
            self.progress.clone(),
            Rc::clone(&self.rows),
            Rc::clone(&self.pulsing),
        );
        gtk::glib::timeout_add_local(std::time::Duration::from_millis(150), move || {
            let rows = rows.borrow();
            let unknown: Vec<&Row> = rows
                .iter()
                .filter(|r| !r.done && r.total.is_none())
                .collect();
            for r in &unknown {
                r.bar.pulse();
            }
            let all_unknown = rows.iter().filter(|r| !r.done).all(|r| r.total.is_none());
            if !unknown.is_empty() && all_unknown {
                bar.pulse();
            }
            let keep = !unknown.is_empty();
            if !keep {
                pulsing.set(false);
            }
            gtk::glib::ControlFlow::from(keep)
        });
    }
}

impl Default for TransfersPanel {
    fn default() -> Self {
        Self::new()
    }
}
