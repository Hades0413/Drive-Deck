//! Cómo se presenta un elemento (sin GTK: se prueba sin pantalla).

use deck_core::{Node, NodeKind, format};

/// Icono simbólico del tema para un elemento.
pub fn icon_for(node: &Node) -> &'static str {
    if node.kind == NodeKind::Album {
        return "view-grid-symbolic";
    }
    if node.kind.is_container() {
        return if node.shared {
            "folder-publicshare-symbolic"
        } else {
            "folder-symbolic"
        };
    }
    if node.kind == NodeKind::Photo {
        return "image-x-generic-symbolic";
    }
    let mime = node.media_type.as_deref().unwrap_or_default();
    let ext = node.extension().unwrap_or_default();
    match (mime.split('/').next().unwrap_or_default(), ext.as_str()) {
        ("image", _) => "image-x-generic-symbolic",
        ("video", _) => "video-x-generic-symbolic",
        ("audio", _) => "audio-x-generic-symbolic",
        (_, "pdf") => "x-office-document-symbolic",
        (_, "doc" | "docx" | "odt" | "rtf" | "md" | "txt") => "x-office-document-symbolic",
        (_, "xls" | "xlsx" | "ods" | "csv") => "x-office-spreadsheet-symbolic",
        (_, "ppt" | "pptx" | "odp") => "x-office-presentation-symbolic",
        (_, "zip" | "tar" | "gz" | "xz" | "7z" | "rar" | "zst" | "deb") => {
            "package-x-generic-symbolic"
        }
        ("text", _) => "text-x-generic-symbolic",
        _ => "text-x-generic-symbolic",
    }
}

/// Columna «Modificado»: en la papelera, la fecha en que se borró.
pub fn date_column(node: &Node) -> String {
    node.trashed
        .as_deref()
        .or(node.modified.as_deref())
        .or(node.created.as_deref())
        .map(format::short_date)
        .unwrap_or_default()
}

/// Columna «Tamaño»: las carpetas no lo indican (como en la web).
pub fn size_column(node: &Node) -> String {
    match node.size {
        Some(size) if !node.kind.is_container() => format::size(size),
        _ => "—".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(name: &str, kind: NodeKind) -> Node {
        Node {
            uid: "v~n".into(),
            parent_uid: None,
            name: Some(name.into()),
            kind,
            media_type: None,
            size: None,
            modified: None,
            created: None,
            shared: false,
            shared_by_link: false,
            trashed: None,
        }
    }

    #[test]
    fn icons() {
        assert_eq!(icon_for(&node("a", NodeKind::Folder)), "folder-symbolic");
        assert_eq!(
            icon_for(&node("a.PDF", NodeKind::File)),
            "x-office-document-symbolic"
        );
        let mut v = node("clip", NodeKind::File);
        v.media_type = Some("video/mp4".into());
        assert_eq!(icon_for(&v), "video-x-generic-symbolic");
    }

    #[test]
    fn columns() {
        let mut f = node("a", NodeKind::File);
        f.size = Some(482_133);
        f.modified = Some("2026-11-01T17:40:12.000Z".into());
        assert_eq!(
            (date_column(&f), size_column(&f)),
            ("2026-11-01 17:40".into(), "471 KB".into())
        );
        f.trashed = Some("2026-12-01T10:00:00Z".into());
        assert_eq!(date_column(&f), "2026-12-01 10:00");
        assert_eq!(size_column(&node("d", NodeKind::Folder)), "—");
    }
}
