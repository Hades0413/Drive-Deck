//! Argumentos de cada operación del CLI (puro y probado: un solo sitio donde
//! cambiar si el CLI cambia su sintaxis).

use std::path::{Path, PathBuf};

use deck_core::{ConflictPolicy, LinkSettings, RemotePath, Role};

fn v(parts: &[&str]) -> Vec<String> {
    parts.iter().map(|s| (*s).to_owned()).collect()
}

fn paths(items: &[RemotePath]) -> impl Iterator<Item = String> + '_ {
    items.iter().map(RemotePath::to_engine)
}

pub fn list(path: &RemotePath) -> Vec<String> {
    let mut a = v(&["filesystem", "list"]);
    a.push(path.to_engine());
    a
}

pub fn info(path: &RemotePath) -> Vec<String> {
    let mut a = v(&["filesystem", "info"]);
    a.push(path.to_engine());
    a
}

pub fn size(path: &RemotePath) -> Vec<String> {
    let mut a = v(&["filesystem", "size"]);
    a.push(path.to_engine());
    a
}

pub fn create_folder(parent: &RemotePath, name: &str) -> Vec<String> {
    let mut a = v(&["filesystem", "create-folder"]);
    a.extend([parent.to_engine(), name.to_owned()]);
    a
}

pub fn rename(path: &RemotePath, new_name: &str) -> Vec<String> {
    let mut a = v(&["filesystem", "rename"]);
    a.extend([path.to_engine(), new_name.to_owned()]);
    a
}

pub fn move_to(items: &[RemotePath], target: &RemotePath) -> Vec<String> {
    let mut a = v(&["filesystem", "move"]);
    a.extend(paths(items));
    a.push(target.to_engine());
    a
}

pub fn trash(items: &[RemotePath]) -> Vec<String> {
    let mut a = v(&["filesystem", "trash"]);
    a.extend(paths(items));
    a
}

pub fn restore(items: &[RemotePath]) -> Vec<String> {
    let mut a = v(&["filesystem", "restore"]);
    a.extend(paths(items));
    a
}

pub fn delete(items: &[RemotePath]) -> Vec<String> {
    let mut a = v(&["filesystem", "delete"]);
    a.extend(paths(items));
    a
}

pub fn empty_trash() -> Vec<String> {
    v(&["filesystem", "empty-trash"])
}

/// Las rutas locales son argumentos sueltos (sin shell): no hace falta escaparlas.
pub fn upload(local: &[PathBuf], parent: &RemotePath, policy: ConflictPolicy) -> Vec<String> {
    let (file, folder) = match policy {
        ConflictPolicy::Skip => ("skip", "merge"),
        ConflictPolicy::Rename => ("rename", "rename"),
        // Subir de nuevo un archivo crea una versión nueva: nada se pierde.
        ConflictPolicy::Replace => ("create-new-revision", "merge"),
    };
    let mut a = v(&["filesystem", "upload", "-f", file, "-d", folder]);
    a.extend(local.iter().map(|p| p.display().to_string()));
    a.push(parent.to_engine());
    a
}

pub fn download(items: &[RemotePath], local_dir: &Path, policy: ConflictPolicy) -> Vec<String> {
    let (file, folder) = match policy {
        ConflictPolicy::Skip => ("skip", "merge"),
        ConflictPolicy::Rename => ("rename", "rename"),
        ConflictPolicy::Replace => ("remove", "merge"),
    };
    let mut a = v(&["filesystem", "download", "-f", file, "-d", folder]);
    a.extend(paths(items));
    a.push(local_dir.display().to_string());
    a
}

/// Enlace público de solo lectura, sin contraseña ni caducidad.
pub fn set_public_link(path: &RemotePath) -> Vec<String> {
    set_url(path, &LinkSettings::default())
}

/// Enlace con su configuración. **Lleva la contraseña**: solo se envía por la
/// entrada del shell del CLI (nunca como argumento de un proceso, que vería
/// cualquiera con `ps`) y los registros la tapan con [`redacted`].
pub fn set_url(path: &RemotePath, settings: &LinkSettings) -> Vec<String> {
    let mut a = v(&["sharing", "set-url", "--role", settings.role.engine()]);
    if let Some(p) = &settings.password {
        a.extend(["--password".to_owned(), p.expose().to_owned()]);
    }
    if let Some(d) = &settings.expires {
        a.extend(["--expiration".to_owned(), d.clone()]);
    }
    a.push(path.to_engine());
    a
}

/// ¿Lleva algo que no puede ir en la línea de órdenes de un proceso?
pub fn is_sensitive(args: &[String]) -> bool {
    args.iter().any(|a| a == "--password")
}

/// Copia para registros: el valor que sigue a `--password` se tapa.
pub fn redacted(args: &[String]) -> Vec<String> {
    let mut out = Vec::with_capacity(args.len());
    let mut hide = false;
    for a in args {
        out.push(if hide {
            "•••".to_owned()
        } else {
            a.clone()
        });
        hide = a == "--password";
    }
    out
}

pub fn share_status(path: &RemotePath) -> Vec<String> {
    let mut a = v(&["sharing", "status"]);
    a.push(path.to_engine());
    a
}

pub fn invite(
    path: &RemotePath,
    emails: &[String],
    role: Role,
    message: Option<&str>,
) -> Vec<String> {
    let mut a = v(&["sharing", "invite"]);
    for e in emails {
        a.extend(["-u".to_owned(), e.trim().to_owned()]);
    }
    a.extend(["-r".to_owned(), role.engine().to_owned()]);
    if let Some(m) = message.map(str::trim).filter(|m| !m.is_empty()) {
        a.extend(["-m".to_owned(), m.to_owned()]);
    }
    a.push(path.to_engine());
    a
}

pub fn remove_member(path: &RemotePath, email: &str) -> Vec<String> {
    let mut a = v(&["sharing", "remove", "-e", email.trim()]);
    a.push(path.to_engine());
    a
}

pub fn copy(items: &[RemotePath], target: &RemotePath) -> Vec<String> {
    let mut a = v(&["filesystem", "copy"]);
    a.extend(paths(items));
    a.push(target.to_engine());
    a
}

pub fn invitations() -> Vec<String> {
    v(&["invitation", "list"])
}

pub fn accept_invitation(uid: &str) -> Vec<String> {
    v(&["invitation", "accept", uid])
}

pub fn reject_invitation(uid: &str) -> Vec<String> {
    v(&["invitation", "reject", uid])
}

pub fn albums() -> Vec<String> {
    v(&["album", "list"])
}

pub fn album_photos(album: &RemotePath) -> Vec<String> {
    let mut a = v(&["album", "photos"]);
    a.push(album.to_engine());
    a
}

pub fn create_album(name: &str) -> Vec<String> {
    v(&["album", "create", name])
}

pub fn delete_album(album: &RemotePath) -> Vec<String> {
    let mut a = v(&["album", "delete"]);
    a.push(album.to_engine());
    a
}

pub fn add_to_album(album: &RemotePath, photos: &[RemotePath]) -> Vec<String> {
    let mut a = v(&["album", "add-photo"]);
    a.push(album.to_engine());
    a.extend(paths(photos));
    a
}

pub fn remove_public_link(path: &RemotePath) -> Vec<String> {
    let mut a = v(&["sharing", "remove-url"]);
    a.push(path.to_engine());
    a
}

pub fn sign_in() -> Vec<String> {
    v(&["auth", "login"])
}

pub fn sign_out() -> Vec<String> {
    v(&["auth", "logout"])
}

#[cfg(test)]
mod tests {
    use super::*;
    use deck_core::Section;

    #[test]
    fn builds_arguments() {
        let docs = RemotePath::root(Section::MyFiles).child("Docs").unwrap();
        let a = RemotePath::root(Section::MyFiles).child("a b").unwrap();
        assert_eq!(list(&docs), ["filesystem", "list", "/my-files/Docs"]);
        assert_eq!(
            create_folder(&docs, "Nueva"),
            ["filesystem", "create-folder", "/my-files/Docs", "Nueva"]
        );
        assert_eq!(
            move_to(std::slice::from_ref(&a), &docs),
            ["filesystem", "move", "/my-files/a b", "/my-files/Docs"]
        );
        assert_eq!(
            upload(
                &[PathBuf::from("/home/u/x.txt")],
                &docs,
                ConflictPolicy::Replace
            ),
            [
                "filesystem",
                "upload",
                "-f",
                "create-new-revision",
                "-d",
                "merge",
                "/home/u/x.txt",
                "/my-files/Docs"
            ]
        );
        assert_eq!(
            download(&[a], Path::new("/home/u/Descargas"), ConflictPolicy::Skip),
            [
                "filesystem",
                "download",
                "-f",
                "skip",
                "-d",
                "merge",
                "/my-files/a b",
                "/home/u/Descargas"
            ]
        );
        assert!(!set_public_link(&docs).iter().any(|s| s == "--password"));
    }

    #[test]
    fn link_settings_and_redaction() {
        let docs = RemotePath::root(Section::MyFiles).child("Docs").unwrap();
        let s = LinkSettings {
            role: Role::Editor,
            password: Some(deck_core::Secret::new("secreta-123")),
            expires: Some("2027-01-10".into()),
        };
        let a = set_url(&docs, &s);
        assert_eq!(
            a,
            [
                "sharing",
                "set-url",
                "--role",
                "editor",
                "--password",
                "secreta-123",
                "--expiration",
                "2027-01-10",
                "/my-files/Docs"
            ]
        );
        assert!(is_sensitive(&a));
        let shown = redacted(&a);
        assert!(!shown.iter().any(|x| x.contains("secreta")));
        assert_eq!(shown[5], "•••");
        assert!(!is_sensitive(&set_public_link(&docs)));
        assert_eq!(
            invite(
                &docs,
                &["a@example.com".into(), "b@example.org".into()],
                Role::Viewer,
                Some(" hola ")
            ),
            [
                "sharing",
                "invite",
                "-u",
                "a@example.com",
                "-u",
                "b@example.org",
                "-r",
                "viewer",
                "-m",
                "hola",
                "/my-files/Docs"
            ]
        );
        let albums = RemotePath::root(Section::Albums).child("Viaje").unwrap();
        assert_eq!(album_photos(&albums), ["album", "photos", "/albums/Viaje"]);
    }
}
