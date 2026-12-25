//! Formato JSON del CLI (documentado en developer.proton.me/drive-cli) y su
//! traducción al dominio. Campos desconocidos se ignoran: tolera versiones nuevas.

use deck_core::{Node, NodeKind, TransferFailure, TransferSummary};
use serde::Deserialize;

#[derive(Debug, Deserialize)]
pub struct CliName {
    pub ok: bool,
    pub value: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CliRevision {
    pub claimed_size: Option<u64>,
    pub claimed_modification_time: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CliNode {
    pub uid: String,
    pub parent_uid: Option<String>,
    pub name: CliName,
    #[serde(rename = "type")]
    pub kind: String,
    pub media_type: Option<String>,
    #[serde(default)]
    pub is_shared: bool,
    #[serde(default)]
    pub is_shared_by_url: bool,
    pub creation_time: Option<String>,
    pub trash_time: Option<String>,
    pub active_revision: Option<CliRevision>,
}

impl From<CliNode> for Node {
    fn from(n: CliNode) -> Self {
        let kind = match n.kind.as_str() {
            "folder" => NodeKind::Folder,
            "photo" => NodeKind::Photo,
            "album" => NodeKind::Album,
            _ => NodeKind::File,
        };
        let (size, modified) = n
            .active_revision
            .map(|r| (r.claimed_size, r.claimed_modification_time))
            .unwrap_or_default();
        Node {
            uid: n.uid,
            parent_uid: n.parent_uid,
            name: n.name.ok.then_some(n.name.value).flatten(),
            kind,
            media_type: n.media_type,
            size,
            modified,
            created: n.creation_time,
            shared: n.is_shared,
            shared_by_link: n.is_shared_by_url,
            trashed: n.trash_time,
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct CliFailure {
    pub name: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CliTransfer {
    #[serde(default)]
    pub transferred_items: u64,
    #[serde(default)]
    pub transferred_bytes: u64,
    #[serde(default)]
    pub skipped_items: u64,
    #[serde(default)]
    pub failed_items: u64,
    #[serde(default)]
    pub failures: Vec<CliFailure>,
}

impl From<CliTransfer> for TransferSummary {
    fn from(t: CliTransfer) -> Self {
        TransferSummary {
            transferred_items: t.transferred_items,
            transferred_bytes: t.transferred_bytes,
            skipped_items: t.skipped_items,
            failed_items: t.failed_items,
            failures: t
                .failures
                .into_iter()
                .map(|f| TransferFailure {
                    name: f.name.unwrap_or_default(),
                    error: f.error.unwrap_or_default(),
                })
                .collect(),
        }
    }
}

/// Resultado por elemento de las operaciones por lotes (trash, move…).
#[derive(Debug, Deserialize)]
pub struct CliBatchItem {
    pub uid: Option<String>,
    pub ok: bool,
    pub error: Option<serde_json::Value>,
}

/// Mensaje legible de los elementos que fallaron en un lote (o `None` si todo fue bien).
pub fn batch_errors(items: &[CliBatchItem]) -> Option<String> {
    let failed: Vec<String> = items
        .iter()
        .filter(|i| !i.ok)
        .map(|i| {
            let why = match &i.error {
                Some(serde_json::Value::String(s)) => s.clone(),
                Some(serde_json::Value::Object(o)) => o
                    .get("message")
                    .and_then(|m| m.as_str())
                    .map(str::to_owned)
                    .unwrap_or_else(|| serde_json::Value::Object(o.clone()).to_string()),
                Some(other) => other.to_string(),
                None => "error desconocido".into(),
            };
            match &i.uid {
                Some(uid) => format!("{uid}: {why}"),
                None => why,
            }
        })
        .collect();
    (!failed.is_empty()).then(|| failed.join("; "))
}

/// Busca la URL pública en la respuesta de `sharing set-url`/`status`
/// (`urlAccess.url` según la guía; se busca en profundidad por si cambia).
pub fn find_public_url(v: &serde_json::Value) -> Option<String> {
    if let Some(url) = v.pointer("/urlAccess/url").and_then(|u| u.as_str()) {
        return Some(url.to_owned());
    }
    match v {
        serde_json::Value::Object(map) => map.values().find_map(find_public_url),
        serde_json::Value::Array(items) => items.iter().find_map(find_public_url),
        serde_json::Value::String(s) if s.starts_with("https://drive.proton.me/urls/") => {
            Some(s.clone())
        }
        _ => None,
    }
}

/// Estado de compartición (`sharing status` / `set-url`). El formato de
/// miembros e invitaciones no está documentado: se buscan los campos por
/// nombre (correo y rol) para tolerar cambios.
pub fn share_status(v: &serde_json::Value) -> deck_core::ShareStatus {
    use deck_core::{Member, PublicLink, Role, Secret, ShareStatus};
    let link = v.get("urlAccess").filter(|u| u.is_object()).and_then(|u| {
        Some(PublicLink {
            url: u.get("url")?.as_str()?.to_owned(),
            role: Role::from_engine(u.get("role").and_then(|r| r.as_str()).unwrap_or("viewer")),
            password: u
                .get("customPassword")
                .and_then(|p| p.as_str())
                .filter(|p| !p.is_empty())
                .map(Secret::new),
            expires: u
                .get("expirationTime")
                .and_then(|e| e.as_str())
                .map(|e| e.chars().take(10).collect()),
            downloads: u
                .get("numberOfInitializedDownloads")
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(0),
        })
    });
    let mut members = Vec::new();
    for (key, pending) in [
        ("members", false),
        ("protonInvitations", true),
        ("nonProtonInvitations", true),
    ] {
        for m in v.get(key).and_then(|a| a.as_array()).into_iter().flatten() {
            if let Some(email) = person_email(m) {
                members.push(Member {
                    email,
                    role: Role::from_engine(m.get("role").and_then(|r| r.as_str()).unwrap_or("")),
                    pending,
                });
            }
        }
    }
    ShareStatus { link, members }
}

/// Correo de la persona invitada o con acceso (no el de quien invitó).
fn person_email(m: &serde_json::Value) -> Option<String> {
    let obj = m.as_object()?;
    const SKIP: [&str; 4] = ["inviter", "creator", "addedby", "author"];
    obj.iter()
        .filter(|(k, _)| {
            let k = k.to_lowercase();
            k.contains("email") && !SKIP.iter().any(|s| k.contains(s))
        })
        .find_map(|(_, v)| v.as_str().map(str::to_owned))
}

/// Invitaciones recibidas (`invitation list`), con los campos que haya.
pub fn invitations(v: &serde_json::Value) -> Vec<deck_core::Invitation> {
    let text = |o: &serde_json::Value, keys: &[&str]| {
        keys.iter()
            .find_map(|k| o.pointer(k).and_then(|x| x.as_str()).map(str::to_owned))
    };
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|i| {
            Some(deck_core::Invitation {
                uid: text(i, &["/uid", "/invitationUid", "/invitation/uid"])?,
                name: text(
                    i,
                    &["/node/name/value", "/name/value", "/nodeName", "/name"],
                ),
                from: text(
                    i,
                    &["/inviterEmail", "/invitation/inviterEmail", "/addedByEmail"],
                ),
                role: deck_core::Role::from_engine(
                    &text(i, &["/role", "/invitation/role"]).unwrap_or_default(),
                ),
            })
        })
        .collect()
}

/// Primera línea `{"signInUrl": …}` de `auth login --json`.
pub fn sign_in_url(line: &str) -> Option<String> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Login {
        sign_in_url: String,
    }
    serde_json::from_str::<Login>(line.trim())
        .ok()
        .map(|l| l.sign_in_url)
        .filter(|u| u.starts_with("https://"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ejemplo de la documentación oficial de `filesystem list --json`.
    const LIST: &str = r#"[{
        "uid": "vol~node1", "parentUid": "vol~root",
        "name": { "ok": true, "value": "report.pdf" },
        "type": "file", "mediaType": "application/pdf",
        "isShared": false, "isSharedByUrl": false,
        "creationTime": "2026-11-02T09:14:00.000Z",
        "activeRevision": { "claimedSize": 482133,
          "claimedModificationTime": "2026-11-01T17:40:12.000Z",
          "claimedDigests": { "sha1": "2fd4", "sha1Verified": true } }
      }, {
        "uid": "vol~node2", "name": { "ok": false, "error": {"message": "x"} },
        "type": "folder", "futureField": 1
      }]"#;

    #[test]
    fn parses_documented_list() {
        let nodes: Vec<Node> = serde_json::from_str::<Vec<CliNode>>(LIST)
            .unwrap()
            .into_iter()
            .map(Node::from)
            .collect();
        assert_eq!(nodes[0].name.as_deref(), Some("report.pdf"));
        assert_eq!(nodes[0].size, Some(482_133));
        assert_eq!(
            nodes[0].modified.as_deref(),
            Some("2026-11-01T17:40:12.000Z")
        );
        assert_eq!(nodes[1].kind, NodeKind::Folder);
        assert_eq!(nodes[1].name, None, "nombre no descifrable");
        assert_eq!(nodes[1].path_segment(), "vol~node2");
    }

    #[test]
    fn parses_transfer_summary() {
        let raw = r#"{"transferredItems":12,"transferredBytes":1048576,"skippedItems":3,
            "failedItems":1,"failures":[{"name":"locked.db","error":"Error: busy"}]}"#;
        let s: TransferSummary = serde_json::from_str::<CliTransfer>(raw).unwrap().into();
        assert_eq!(
            (s.transferred_items, s.skipped_items, s.failed_items),
            (12, 3, 1)
        );
        assert_eq!(s.failures[0].name, "locked.db");
    }

    #[test]
    fn batch_and_links_and_login() {
        let items: Vec<CliBatchItem> = serde_json::from_str(
            r#"[{"uid":"a","ok":true},{"uid":"b","ok":false,"error":{"message":"locked"}}]"#,
        )
        .unwrap();
        assert_eq!(batch_errors(&items).as_deref(), Some("b: locked"));
        assert_eq!(batch_errors(&items[..1]), None);

        let v: serde_json::Value =
            serde_json::from_str(r#"{"urlAccess":{"url":"https://drive.proton.me/urls/ABC#k"}}"#)
                .unwrap();
        assert_eq!(
            find_public_url(&v).as_deref(),
            Some("https://drive.proton.me/urls/ABC#k")
        );

        assert_eq!(
            sign_in_url(r#"{"signInUrl":"https://account.proton.me/x"}"#).as_deref(),
            Some("https://account.proton.me/x")
        );
        assert_eq!(sign_in_url(r#"{"signInUrl":"javascript:alert(1)"}"#), None);
        assert_eq!(sign_in_url("Authentication successful"), None);
    }

    #[test]
    fn parses_share_status() {
        let v: serde_json::Value = serde_json::from_str(r#"{
            "protonInvitations":[{"uid":"i1","inviteeEmail":"ana@example.com","inviterEmail":"yo@example.com","role":"editor"}],
            "nonProtonInvitations":[],
            "members":[{"uid":"m1","email":"luis@example.org","role":"viewer","addedByEmail":"yo@example.com"}],
            "urlAccess":{"uid":"u","role":"viewer","url":"https://drive.proton.me/urls/AB#cd",
                "customPassword":"abcdefgh","expirationTime":"2027-01-10T00:00:00.000Z",
                "numberOfInitializedDownloads":3,"creatorEmail":"yo@example.com"},
            "editorsCanShare":false}"#).unwrap();
        let s = share_status(&v);
        let link = s.link.unwrap();
        assert_eq!(link.url, "https://drive.proton.me/urls/AB#cd");
        assert_eq!(link.password.unwrap().expose(), "abcdefgh");
        assert_eq!(link.expires.as_deref(), Some("2027-01-10"));
        assert_eq!(link.downloads, 3);
        assert_eq!(s.members.len(), 2);
        assert_eq!(s.members[0].email, "luis@example.org");
        assert!(!s.members[0].pending);
        assert_eq!(s.members[1].email, "ana@example.com");
        assert_eq!(s.members[1].role, deck_core::Role::Editor);
        assert!(s.members[1].pending);
        // Sin enlace ni miembros.
        let empty = share_status(&serde_json::json!({"members":[],"urlAccess":null}));
        assert!(empty.link.is_none() && empty.members.is_empty());
    }

    #[test]
    fn parses_invitations_leniently() {
        let v = serde_json::json!([{"uid":"inv-1","node":{"name":{"value":"Proyecto"}},"inviterEmail":"ana@example.com","role":"editor"},{"sin":"uid"}]);
        let list = invitations(&v);
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].name.as_deref(), Some("Proyecto"));
        assert_eq!(list[0].from.as_deref(), Some("ana@example.com"));
    }
}
