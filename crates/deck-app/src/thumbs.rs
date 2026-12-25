//! Miniaturas de imágenes para la lista.
//!
//! Pensado para gastar lo mínimo:
//! - solo se piden para filas **visibles** (al reciclarse una fila, su
//!   petición deja de interesar y se descarta sin descargar nada);
//! - se generan de una en una, la última pedida primero (lo que se ve ahora);
//! - por un motor aparte (su propia sesión del CLI, que se cierra sola tras 2
//!   min sin uso), así nunca retrasan lo que hace el usuario;
//! - se guardan en disco a 96 px: cada imagen se descarga una sola vez;
//! - en memoria, como mucho [`MEMORY`] texturas.

use std::cell::RefCell;
use std::collections::{HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use deck_core::{DriveService, Node, RemotePath};
use relm4::gtk::{self, gdk, gdk_pixbuf, gio, glib, prelude::*};
use tokio::sync::{mpsc, oneshot};

use crate::ui::preview::{self, Kind};

/// Imágenes más grandes no se descargan para hacer su miniatura.
const MAX_SOURCE: u64 = 15 * 1024 * 1024;
const SIZE: i32 = 96;
const MEMORY: usize = 300;
/// Más archivos que esto en disco: se borran los más antiguos al arrancar.
const DISK_FILES: usize = 3000;

struct Request {
    key: String,
    path: RemotePath,
    file_name: String,
    reply: oneshot::Sender<bool>,
}

struct Inner {
    dir: PathBuf,
    memory: RefCell<VecDeque<(String, gdk::Texture)>>,
    /// Claves de las filas visibles ahora mismo (las comparte el trabajador).
    wanted: Arc<Mutex<HashSet<String>>>,
    tx: mpsc::UnboundedSender<Request>,
}

/// Servicio de miniaturas (vive en el hilo de la interfaz).
#[derive(Clone)]
pub struct Thumbnails(Rc<Inner>);

thread_local! {
    static SERVICE: RefCell<Option<Thumbnails>> = const { RefCell::new(None) };
}

/// Activa (o desactiva con `None`) las miniaturas para toda la interfaz.
pub fn install(service: Option<Thumbnails>) {
    SERVICE.with(|s| *s.borrow_mut() = service);
}

fn service() -> Option<Thumbnails> {
    SERVICE.with(|s| s.borrow().clone())
}

pub fn dir() -> PathBuf {
    crate::services::Services::cache_dir().join("thumbs")
}

/// Clave estable: cambia si cambia el archivo (nueva fecha de modificación).
fn key(node: &Node) -> String {
    // FNV-1a: corto, sin dependencias y suficiente para nombrar archivos.
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in node
        .uid
        .bytes()
        .chain(node.modified.as_deref().unwrap_or("").bytes())
    {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}")
}

/// ¿Merece miniatura?
pub fn eligible(node: &Node) -> bool {
    preview::kind_of(node) == Some(Kind::Image)
        && node.size.is_some_and(|s| s <= MAX_SOURCE)
        && node.name.is_some()
}

/// Para una fila recién enlazada: pone la miniatura si existe o la pide.
/// `bound` es el UID que muestra la fila ahora (para no pintar en una fila
/// que ya se recicló para otro elemento).
pub fn attach(node: &Node, path: &RemotePath, image: &gtk::Image, bound: &Rc<RefCell<String>>) {
    let Some(service) = service() else { return };
    // Las fotos de un álbum no se descargan por ruta: se ven en «Fotos».
    if eligible(node) && path.section() != deck_core::Section::Albums {
        service.attach(node, path, image, bound);
    }
}

/// La fila deja de mostrar `node`.
pub fn detach(node: &Node) {
    if let Some(service) = service() {
        service
            .0
            .wanted
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&key(node));
    }
}

impl Thumbnails {
    pub fn new(drive: Arc<dyn DriveService>) -> Self {
        let dir = dir();
        let _ = std::fs::create_dir_all(&dir);
        prune(&dir);
        let (tx, rx) = mpsc::unbounded_channel();
        let wanted = Arc::new(Mutex::new(HashSet::new()));
        relm4::spawn(worker(drive, dir.clone(), rx, Arc::clone(&wanted)));
        Self(Rc::new(Inner {
            dir,
            memory: RefCell::new(VecDeque::new()),
            wanted,
            tx,
        }))
    }

    fn cached(&self, key: &str) -> Option<gdk::Texture> {
        let mut memory = self.0.memory.borrow_mut();
        let i = memory.iter().position(|(k, _)| k == key)?;
        let entry = memory.remove(i)?;
        let texture = entry.1.clone();
        memory.push_back(entry);
        Some(texture)
    }

    fn remember(&self, key: String, texture: gdk::Texture) {
        let mut memory = self.0.memory.borrow_mut();
        if memory.len() >= MEMORY {
            memory.pop_front();
        }
        memory.push_back((key, texture));
    }

    fn attach(
        &self,
        node: &Node,
        path: &RemotePath,
        image: &gtk::Image,
        bound: &Rc<RefCell<String>>,
    ) {
        let key = key(node);
        if let Some(texture) = self.cached(&key) {
            image.set_paintable(Some(&texture));
            return;
        }
        self.0
            .wanted
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(key.clone());
        let file = self.0.dir.join(format!("{key}.png"));
        let (me, image, bound, uid) = (
            self.clone(),
            image.clone(),
            Rc::clone(bound),
            node.uid.clone(),
        );
        let (path, file_name) = (path.clone(), node.name.clone().unwrap_or_default());
        glib::spawn_future_local(async move {
            if !file.exists() {
                let (reply, ready) = oneshot::channel();
                let request = Request {
                    key: key.clone(),
                    path,
                    file_name,
                    reply,
                };
                if me.0.tx.send(request).is_err() || !ready.await.unwrap_or(false) {
                    return;
                }
            }
            let Ok((bytes, _)) = gio::File::for_path(&file).load_bytes_future().await else {
                return;
            };
            let Ok(texture) = gdk::Texture::from_bytes(&bytes) else {
                return;
            };
            me.remember(key, texture.clone());
            if *bound.borrow() == uid {
                image.set_paintable(Some(&texture));
            }
        });
    }
}

/// Descarga y reduce, de una en una, lo último que se pidió primero.
async fn worker(
    drive: Arc<dyn DriveService>,
    dir: PathBuf,
    mut rx: mpsc::UnboundedReceiver<Request>,
    wanted: Arc<Mutex<HashSet<String>>>,
) {
    let mut stack: Vec<Request> = Vec::new();
    loop {
        if stack.is_empty() {
            match rx.recv().await {
                Some(r) => stack.push(r),
                None => return,
            }
        }
        while let Ok(r) = rx.try_recv() {
            stack.push(r);
        }
        let Some(req) = stack.pop() else { continue };
        let still_wanted = wanted
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains(&req.key);
        let dest = dir.join(format!("{}.png", req.key));
        if !still_wanted || dest.exists() {
            let _ = req.reply.send(dest.exists());
            continue;
        }
        let ok = make(drive.as_ref(), &dir, &req, &dest).await;
        let _ = req.reply.send(ok);
    }
}

async fn make(drive: &dyn DriveService, dir: &Path, req: &Request, dest: &Path) -> bool {
    let work = dir.join(format!("{}.part", req.key));
    let _ = tokio::fs::create_dir_all(&work).await;
    let fetched = drive.fetch(&req.path, &work).await;
    let source = work.join(&req.file_name);
    let dest_owned = dest.to_path_buf();
    let ok = match fetched {
        Ok(s) if s.failures.is_empty() && source.is_file() => {
            tokio::task::spawn_blocking(move || {
                gdk_pixbuf::Pixbuf::from_file_at_scale(&source, SIZE, SIZE, true)
                    .and_then(|p| p.savev(&dest_owned, "png", &[]))
                    .is_ok()
            })
            .await
            .unwrap_or(false)
        }
        Ok(_) => false,
        Err(e) => {
            tracing::info!("miniatura no disponible: {e}");
            false
        }
    };
    let _ = tokio::fs::remove_dir_all(&work).await;
    ok
}

/// Mantiene acotada la carpeta de miniaturas (borra las más antiguas).
fn prune(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<(std::time::SystemTime, PathBuf)> = entries
        .filter_map(Result::ok)
        .filter_map(|e| {
            let path = e.path();
            if path.extension().is_some_and(|x| x == "part") {
                let _ = std::fs::remove_dir_all(&path); // restos de un cierre brusco
                return None;
            }
            Some((e.metadata().ok()?.modified().ok()?, path))
        })
        .collect();
    if files.len() > DISK_FILES {
        files.sort();
        for (_, path) in files.iter().take(files.len() - DISK_FILES) {
            let _ = std::fs::remove_file(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use deck_core::NodeKind;

    fn node(uid: &str, modified: &str, size: u64) -> Node {
        Node {
            uid: uid.into(),
            parent_uid: None,
            name: Some("foto.jpg".into()),
            kind: NodeKind::File,
            media_type: Some("image/jpeg".into()),
            size: Some(size),
            modified: Some(modified.into()),
            created: None,
            shared: false,
            shared_by_link: false,
            trashed: None,
        }
    }

    #[test]
    fn keys_change_with_the_file() {
        let a = node("v~1", "2026-01-01", 10);
        assert_eq!(key(&a), key(&a.clone()));
        assert_ne!(key(&a), key(&node("v~1", "2026-01-02", 10)));
        assert_ne!(key(&a), key(&node("v~2", "2026-01-01", 10)));
        assert_eq!(key(&a).len(), 16);
    }

    #[test]
    fn only_reasonable_images() {
        assert!(eligible(&node("v~1", "x", 1000)));
        assert!(!eligible(&node("v~1", "x", MAX_SOURCE + 1)));
    }

    #[test]
    fn prune_keeps_the_newest() {
        let dir = std::env::temp_dir().join(format!("deck-thumbs-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("x.part")).unwrap();
        for i in 0..(DISK_FILES + 3) {
            std::fs::write(dir.join(format!("{i}.png")), b"").unwrap();
        }
        prune(&dir);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), DISK_FILES);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
