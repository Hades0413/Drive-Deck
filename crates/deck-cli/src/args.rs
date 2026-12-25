//! Argumentos de cada operación del CLI (puro y probado: un solo sitio donde
//! cambiar si el CLI cambia su sintaxis).

use std::path::{Path, PathBuf};

use deck_core::{ConflictPolicy, RemotePath};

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

/// Enlace público de solo lectura. La contraseña del enlace no se pasa aquí: el
/// CLI solo la admite como argumento, visible para otros procesos del equipo.
pub fn set_public_link(path: &RemotePath) -> Vec<String> {
    let mut a = v(&["sharing", "set-url", "--role", "viewer"]);
    a.push(path.to_engine());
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
}
