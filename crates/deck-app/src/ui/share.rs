//! Diálogo «Compartir» (como en la web): enlace público con permiso,
//! contraseña y caducidad, y personas con acceso o invitadas.
//!
//! No habla con el motor: devuelve lo que el usuario pide como
//! [`ShareCommand`] y la ventana lo convierte en acciones. Así el diálogo se
//! puede reutilizar y probar sin red.

use deck_core::sharing::{is_email, is_iso_date};
use deck_core::{LinkSettings, Role, Secret, ShareStatus};
use relm4::adw::{self, prelude::*};
use relm4::gtk;

/// Lo que el usuario pide desde el diálogo.
#[derive(Debug, Clone)]
pub enum ShareCommand {
    SaveLink(LinkSettings),
    RemoveLink,
    CopyLink(String),
    Invite {
        emails: Vec<String>,
        role: Role,
        message: Option<String>,
    },
    RemoveMember(String),
}

const LINK_ROLES: [Role; 2] = [Role::Viewer, Role::Editor];

fn roles_model(roles: &[Role]) -> gtk::StringList {
    let labels: Vec<&str> = roles.iter().map(|r| r.label()).collect();
    gtk::StringList::new(&labels)
}

/// Separa «a@example.com, b@example.org; c@example.net» en correos; `Err` con el primero no válido.
pub fn parse_emails(text: &str) -> Result<Vec<String>, String> {
    let emails: Vec<String> = text
        .split([',', ';', ' ', '\n'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect();
    match emails.iter().find(|e| !is_email(e)) {
        Some(bad) => Err(bad.clone()),
        None => Ok(emails),
    }
}

/// Lee el formulario del enlace; `Err` con el motivo si algo no vale.
fn link_settings(role: u32, password: &str, expires: &str) -> Result<LinkSettings, String> {
    let settings = LinkSettings {
        role: LINK_ROLES.get(role as usize).copied().unwrap_or_default(),
        password: (!password.is_empty()).then(|| Secret::new(password)),
        expires: {
            let e = expires.trim();
            if e.is_empty() {
                None
            } else if is_iso_date(e) {
                Some(e.to_owned())
            } else {
                return Err(format!("La fecha «{e}» no vale: usa AAAA-MM-DD"));
            }
        },
    };
    settings.validate().map_err(|e| {
        let text = e.to_string();
        let mut c = text.chars();
        c.next()
            .map(|f| f.to_uppercase().collect::<String>() + c.as_str())
            .unwrap_or_default()
    })?;
    Ok(settings)
}

pub fn show(
    parent: &impl IsA<gtk::Widget>,
    name: &str,
    status: &ShareStatus,
    on_command: impl Fn(ShareCommand) + 'static,
) {
    let on_command = std::rc::Rc::new(on_command);
    let page = adw::PreferencesPage::new();
    let dialog = adw::PreferencesDialog::builder()
        .title(format!("Compartir «{name}»"))
        .content_width(560)
        .content_height(680)
        .search_enabled(false)
        .build();

    // --- Enlace público ------------------------------------------------------
    let link_group = adw::PreferencesGroup::builder()
        .title("Enlace público")
        .description("Cualquiera con el enlace (y la contraseña, si pones una) podrá abrirlo.")
        .build();
    if let Some(link) = &status.link {
        let copy = gtk::Button::builder()
            .icon_name("edit-copy-symbolic")
            .tooltip_text("Copiar enlace")
            .valign(gtk::Align::Center)
            .css_classes(["flat"])
            .build();
        let row = adw::ActionRow::builder()
            .title(&link.url)
            .title_lines(1)
            .subtitle(format!(
                "{} · {} descarga{}{}",
                link.role.label(),
                link.downloads,
                if link.downloads == 1 { "" } else { "s" },
                link.expires
                    .as_deref()
                    .map(|d| format!(" · caduca el {d}"))
                    .unwrap_or_default()
            ))
            .build();
        row.add_suffix(&copy);
        let (url, cmd, d) = (link.url.clone(), on_command.clone(), dialog.clone());
        copy.connect_clicked(move |_| {
            cmd(ShareCommand::CopyLink(url.clone()));
            super::dialogs::close_later(d.upcast_ref());
        });
        link_group.add(&row);
    }
    let role_row = adw::ComboRow::builder()
        .title("Permiso")
        .model(&roles_model(&LINK_ROLES))
        .build();
    let current_role = status.link.as_ref().map_or(Role::Viewer, |l| l.role);
    role_row.set_selected(
        LINK_ROLES
            .iter()
            .position(|r| *r == current_role)
            .unwrap_or(0) as u32,
    );
    let password_row = adw::PasswordEntryRow::builder()
        .title("Contraseña (opcional, 8–50 caracteres)")
        .build();
    if let Some(p) = status.link.as_ref().and_then(|l| l.password.as_ref()) {
        password_row.set_text(p.expose());
    }
    let expires_row = adw::EntryRow::builder()
        .title("Caduca el (AAAA-MM-DD, opcional)")
        .build();
    if let Some(d) = status.link.as_ref().and_then(|l| l.expires.as_deref()) {
        expires_row.set_text(d);
    }
    link_group.add(&role_row);
    link_group.add(&password_row);
    link_group.add(&expires_row);
    let save = gtk::Button::builder()
        .label(if status.link.is_some() {
            "Guardar cambios"
        } else {
            "Crear enlace"
        })
        .css_classes(["suggested-action", "pill"])
        .build();
    let buttons = gtk::Box::builder()
        .spacing(12)
        .halign(gtk::Align::End)
        .margin_top(12)
        .build();
    if status.link.is_some() {
        let remove = gtk::Button::builder()
            .label("Quitar enlace")
            .css_classes(["destructive-action", "pill"])
            .build();
        let (cmd, d) = (on_command.clone(), dialog.clone());
        remove.connect_clicked(move |_| {
            cmd(ShareCommand::RemoveLink);
            super::dialogs::close_later(d.upcast_ref());
        });
        buttons.append(&remove);
    }
    buttons.append(&save);
    link_group.add(&buttons);
    {
        let (cmd, d) = (on_command.clone(), dialog.clone());
        let (role_row, password_row, expires_row) =
            (role_row.clone(), password_row.clone(), expires_row.clone());
        save.connect_clicked(move |_| {
            match link_settings(
                role_row.selected(),
                &password_row.text(),
                &expires_row.text(),
            ) {
                Ok(settings) => {
                    cmd(ShareCommand::SaveLink(settings));
                    super::dialogs::close_later(d.upcast_ref());
                }
                Err(why) => d.add_toast(adw::Toast::new(&why)),
            }
        });
    }
    page.add(&link_group);

    // --- Personas ------------------------------------------------------------
    let people = adw::PreferencesGroup::builder()
        .title("Personas con acceso")
        .description("Se les envía una invitación por correo.")
        .build();
    for m in &status.members {
        let row = adw::ActionRow::builder()
            .title(&m.email)
            .subtitle(if m.pending {
                format!("{} · invitación pendiente", m.role.label())
            } else {
                m.role.label().to_owned()
            })
            .build();
        let remove = gtk::Button::builder()
            .icon_name("user-trash-symbolic")
            .tooltip_text("Quitar acceso")
            .valign(gtk::Align::Center)
            .css_classes(["flat"])
            .build();
        let (email, cmd, d) = (m.email.clone(), on_command.clone(), dialog.clone());
        remove.connect_clicked(move |_| {
            cmd(ShareCommand::RemoveMember(email.clone()));
            super::dialogs::close_later(d.upcast_ref());
        });
        row.add_suffix(&remove);
        people.add(&row);
    }
    let emails_row = adw::EntryRow::builder()
        .title("Invitar por correo (separa con comas)")
        .build();
    let invite_role = adw::ComboRow::builder()
        .title("Permiso")
        .model(&roles_model(&LINK_ROLES))
        .build();
    let message_row = adw::EntryRow::builder()
        .title("Mensaje (opcional; va sin cifrar en el correo)")
        .build();
    let invite = gtk::Button::builder()
        .label("Invitar")
        .css_classes(["suggested-action", "pill"])
        .halign(gtk::Align::End)
        .margin_top(12)
        .build();
    people.add(&emails_row);
    people.add(&invite_role);
    people.add(&message_row);
    people.add(&invite);
    {
        let (cmd, d) = (on_command.clone(), dialog.clone());
        invite.connect_clicked(move |_| match parse_emails(&emails_row.text()) {
            Ok(emails) if !emails.is_empty() => {
                let message = message_row.text().trim().to_owned();
                cmd(ShareCommand::Invite {
                    emails,
                    role: LINK_ROLES
                        .get(invite_role.selected() as usize)
                        .copied()
                        .unwrap_or_default(),
                    message: (!message.is_empty()).then_some(message),
                });
                super::dialogs::close_later(d.upcast_ref());
            }
            Ok(_) => d.add_toast(adw::Toast::new("Escribe al menos un correo")),
            Err(bad) => d.add_toast(adw::Toast::new(&format!("«{bad}» no es un correo válido"))),
        });
    }
    page.add(&people);

    dialog.add(&page);
    dialog.present(Some(parent));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_email_lists() {
        assert_eq!(
            parse_emails("ana@example.com, luis@example.org;  eva@example.net").unwrap(),
            ["ana@example.com", "luis@example.org", "eva@example.net"]
        );
        assert_eq!(parse_emails("ana@example.com, nope").unwrap_err(), "nope");
        assert!(parse_emails("  ").unwrap().is_empty());
    }

    #[test]
    fn reads_link_form() {
        let s = link_settings(1, "larga-123", "2027-01-10").unwrap();
        assert_eq!(s.role, Role::Editor);
        assert_eq!(s.password.unwrap().expose(), "larga-123");
        assert!(link_settings(0, "", "").unwrap().password.is_none());
        assert!(
            link_settings(0, "corta", "")
                .unwrap_err()
                .starts_with("La contraseña")
        );
        assert!(
            link_settings(0, "", "mañana")
                .unwrap_err()
                .contains("AAAA-MM-DD")
        );
    }
}
