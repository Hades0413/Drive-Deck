//! Cómo se presenta un elemento (sin GTK: se prueba sin pantalla).

use deck_core::{Node, NodeKind, format};

/// Icono simbólico del tema para un elemento.
pub fn icon_for(node: &Node) -> &'static str {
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

/// Segunda línea de la fila: «471 KB · 2026-11-01 17:40».
pub fn subtitle(node: &Node) -> String {
    let mut parts = Vec::with_capacity(3);
    if let Some(size) = node.size.filter(|_| !node.kind.is_container()) {
        parts.push(format::size(size));
    }
    if let Some(date) = node
        .trashed
        .as_deref()
        .or(node.modified.as_deref())
        .or(node.created.as_deref())
    {
        let prefix = if node.trashed.is_some() {
            "En la papelera desde "
        } else {
            ""
        };
        parts.push(format!("{prefix}{}", format::short_date(date)));
    }
    if node.kind.is_container() && parts.is_empty() {
        parts.push("Carpeta".into());
    }
    parts.join(" · ")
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
    fn subtitles() {
        let mut f = node("a", NodeKind::File);
        f.size = Some(482_133);
        f.modified = Some("2026-11-01T17:40:12.000Z".into());
        assert_eq!(subtitle(&f), "471 KB · 2026-11-01 17:40");
        f.trashed = Some("2026-12-01T10:00:00Z".into());
        assert_eq!(
            subtitle(&f),
            "471 KB · En la papelera desde 2026-12-01 10:00"
        );
        assert_eq!(subtitle(&node("d", NodeKind::Folder)), "Carpeta");
    }
}
