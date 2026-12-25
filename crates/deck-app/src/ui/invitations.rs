//! Invitaciones recibidas: aceptar o rechazar lo que otras personas comparten.

use deck_core::Invitation;
use relm4::adw::{self, prelude::*};
use relm4::gtk;

/// Respuesta del usuario a una invitación.
#[derive(Debug, Clone)]
pub enum Answer {
    Accept(String),
    Reject(String),
}

pub fn show(
    parent: &impl IsA<gtk::Widget>,
    list: &[Invitation],
    on_answer: impl Fn(Answer) + 'static,
) {
    let on_answer = std::rc::Rc::new(on_answer);
    let dialog = adw::PreferencesDialog::builder()
        .title("Invitaciones")
        .content_width(520)
        .content_height(420)
        .search_enabled(false)
        .build();
    let group = adw::PreferencesGroup::builder()
        .description("Al aceptar, aparece en «Compartido conmigo».")
        .build();
    for inv in list {
        let row = adw::ActionRow::builder()
            .title_lines(1)
            .subtitle_lines(1)
            .title(inv.name.as_deref().unwrap_or("Elemento compartido"))
            .subtitle(match &inv.from {
                Some(from) => format!("De {from} · {}", inv.role.label()),
                None => inv.role.label().to_owned(),
            })
            .build();
        for (label, class, accept) in [
            ("Rechazar", "flat", false),
            ("Aceptar", "suggested-action", true),
        ] {
            let b = gtk::Button::builder()
                .label(label)
                .valign(gtk::Align::Center)
                .css_classes([class])
                .build();
            let (uid, cb, d) = (inv.uid.clone(), on_answer.clone(), dialog.clone());
            b.connect_clicked(move |_| {
                cb(if accept {
                    Answer::Accept(uid.clone())
                } else {
                    Answer::Reject(uid.clone())
                });
                super::dialogs::close_later(d.upcast_ref());
            });
            row.add_suffix(&b);
        }
        group.add(&row);
    }
    let page = adw::PreferencesPage::new();
    page.add(&group);
    dialog.add(&page);
    dialog.present(Some(parent));
}
