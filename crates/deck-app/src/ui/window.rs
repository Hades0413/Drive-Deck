//! Ventana principal: recibe mensajes, lanza casos de uso y refleja el estado.
//! No sabe cómo se habla con Proton Drive (eso es `DriveService`), cómo se leen
//! archivos protegidos (eso es `local`) ni cómo se construyen los widgets (eso
//! es `layout`).

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use deck_cli::{CliInstaller, CliRelease};
use deck_core::listing::{self, Query, SortKey, SortOrder};
use deck_core::{
    Action, ConflictPolicy, DriveError, DriveResult, DriveService, Invitation, ListingCache, Node,
    Outcome, Refresh, RemotePath, Section, ShareStatus, TransferWatch, format,
};
use relm4::adw::{self, prelude::*};
use relm4::gtk::{self, gdk, gio, glib};
use relm4::typed_view::list::TypedListView;
use relm4::{Component, ComponentParts, ComponentSender};

use super::dialogs::{self, ProtectedChoice, TextRequest};
use super::file_row::FileItem;
use super::invitations;
use super::layout::{Layout, page};
use super::preview;
use super::share::{self, ShareCommand};
use crate::local;
use crate::services::Services;
use crate::settings::Settings;
use crate::store::{ListingStore, Snapshot};
use crate::thumbs;

const CACHE_FOLDERS: usize = 48;
/// Subcarpetas que se listan por adelantado al abrir una carpeta.
const PREFETCH_MAX: usize = 8;
/// Pausa antes de precargar: lo que pida el usuario va primero.
const PREFETCH_DELAY: std::time::Duration = std::time::Duration::from_millis(700);
/// Agrupa escrituras de la caché en disco.
const SAVE_DELAY: std::time::Duration = std::time::Duration::from_secs(2);
const REPO_URL: &str = "https://github.com/Hades0413/Drive-Deck";
/// Hasta este tamaño, «Abrir» usa la sesión abierta (rápido); más grande, un
/// proceso aparte para no bloquear la navegación.
const QUICK_OPEN_MAX: u64 = 64 * 1024 * 1024;
/// Acciones del menú que solo valen donde se puede subir.
const UPLOAD_ACTIONS: [&str; 4] = [
    "upload-files",
    "upload-folders",
    "new-folder",
    "upload-protected",
];

/// En qué punto está la app.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Stage {
    NeedsEngine,
    Installing,
    Checking,
    SignedOut,
    SigningIn { url: Option<String> },
    Failed(String),
    Browsing,
}

/// Subida ya decidida: lo legible va directo, lo protegido pasa por el ayudante.
#[derive(Debug, Clone)]
pub struct UploadPlan {
    readable: Vec<PathBuf>,
    protected: Vec<PathBuf>,
    parent: RemotePath,
    policy: ConflictPolicy,
    /// Bytes de lo legible (lo protegido se suma tras copiarlo).
    bytes: u64,
}

#[derive(Debug, Clone)]
pub enum Msg {
    StatusAction,
    InstallEngine,
    SignIn,
    SignOut,
    OpenSection(Section),
    Up,
    Reload,
    Activate(u32),
    SelectionChanged,
    SearchChanged(String),
    SortBy(SortKey),
    NewFolder,
    PickUpload {
        folders: bool,
    },
    PickProtectedPath,
    Upload(Vec<PathBuf>),
    StartUpload(UploadPlan),
    OpenSelected,
    DownloadSelected,
    LinkSelected,
    /// Orden del diálogo «Compartir» sobre un elemento.
    Share(RemotePath, ShareCommand),
    ShowInvitations,
    NewAlbum,
    AddToAlbumSelected,
    CopySelected,
    CutSelected,
    CancelCut,
    Paste,
    RenameSelected,
    TrashSelected,
    RestoreSelected,
    DeleteSelected,
    EmptyTrash,
    Run(Action),
    /// Archivos recibidos del sistema («Abrir con», `drive-deck archivo…`).
    FromSystem(Vec<PathBuf>),
    PreviewSelected,
    CloseRequested,
    Preferences,
    SetSettings(Settings),
    /// Pinta la carpeta actual desde la caché (sin pedirla).
    ShowCached,
    CancelTransfer(u64),
    Prefetch,
    SaveListings,
    CheckEngine {
        manual: bool,
    },
    About,
}

#[derive(Debug)]
pub enum Cmd {
    InstallProgress(u64, Option<u64>),
    ShareStatus {
        path: RemotePath,
        name: String,
        result: DriveResult<ShareStatus>,
    },
    Invitations(DriveResult<Vec<Invitation>>),
    AlbumsForAdd {
        photos: Vec<RemotePath>,
        result: DriveResult<Vec<Node>>,
    },
    Installed(DriveResult<(PathBuf, String)>),
    Session(DriveResult<bool>),
    SignInUrl(String),
    SignInDone(DriveResult<()>),
    SignedOut(DriveResult<()>),
    Listed {
        seq: u64,
        path: RemotePath,
        result: DriveResult<Vec<Node>>,
    },
    Prefetched {
        path: RemotePath,
        result: DriveResult<Vec<Node>>,
    },
    Access {
        parent: RemotePath,
        scan: local::Scan,
    },
    Progress {
        id: u64,
        bytes: u64,
    },
    TransferTotal {
        id: u64,
        total: u64,
    },
    Saved,
    Done {
        id: u64,
        result: DriveResult<Outcome>,
    },
    Opened {
        id: u64,
        result: DriveResult<PathBuf>,
        then: AfterFetch,
    },
    Usage(DriveResult<u64>),
    EngineUpdate {
        manual: bool,
        result: DriveResult<Option<CliRelease>>,
    },
}

/// Qué hacer con un archivo una vez descargado para verlo.
#[derive(Debug, Clone)]
pub enum AfterFetch {
    Launch,
    Preview { name: String, kind: preview::Kind },
}

pub struct App {
    window: adw::ApplicationWindow,
    services: Services,
    drive: Option<Arc<dyn DriveService>>,
    engine_path: Option<PathBuf>,
    stage: Stage,
    location: RemotePath,
    cache: ListingCache,
    /// Número de la última petición de listado: descarta respuestas viejas.
    seq: u64,
    loading: bool,
    query: Rc<RefCell<Query>>,
    sort: SortOrder,
    /// Elementos cortados o copiados a la espera de pegarlos en otra carpeta.
    cut: Vec<RemotePath>,
    /// Lo que espera en `cut` se copia (si no, se mueve).
    copying: bool,
    /// Invitaciones recibidas pendientes de responder.
    invitations: Vec<Invitation>,
    /// Operaciones rápidas en curso (las transferencias van al panel).
    running: Vec<(u64, String)>,
    next_id: u64,
    /// Cómo cancelar cada transferencia en curso.
    cancels: HashMap<u64, tokio::sync::oneshot::Sender<()>>,
    /// Subcarpetas pendientes de precargar (de la carpeta actual).
    prefetch: VecDeque<RemotePath>,
    prefetching: bool,
    store: ListingStore,
    save_scheduled: bool,
    /// Se muestra la última copia guardada mientras arranca la sesión.
    connecting: bool,
    settings: Settings,
    /// Archivos llegados del sistema antes de tener sesión.
    pending_upload: Vec<PathBuf>,
}

pub struct Widgets {
    ui: Layout,
    list: TypedListView<FileItem, gtk::MultiSelection>,
}

impl Component for App {
    type Init = Services;
    type Input = Msg;
    type Output = ();
    type CommandOutput = Cmd;
    type Root = adw::ApplicationWindow;
    type Widgets = Widgets;

    fn init_root() -> Self::Root {
        adw::ApplicationWindow::builder()
            .title("Drive Deck")
            .icon_name(crate::APP_ID)
            .default_width(1100)
            .default_height(720)
            .width_request(360)
            .height_request(420)
            .build()
    }

    fn init(
        services: Services,
        window: Self::Root,
        sender: ComponentSender<Self>,
    ) -> ComponentParts<Self> {
        let ui = Layout::build(&window);
        window.set_content(Some(&ui.toasts));

        let query = Rc::new(RefCell::new(Query::default()));
        let mut list: TypedListView<FileItem, gtk::MultiSelection> = TypedListView::new();
        {
            let query = Rc::clone(&query);
            list.add_filter(move |item: &FileItem| query.borrow().matches(&item.node));
        }
        list.view.add_css_class("file-list");
        list.view.set_enable_rubberband(true);
        ui.list_scroller.set_child(Some(&list.view));

        connect(&window, &ui, &list, &sender);

        let (drive, engine_path) = match services.connect() {
            Some((d, p)) => (Some(d), Some(p)),
            None => (None, None),
        };
        let mut model = App {
            window: window.clone(),
            services,
            drive,
            engine_path,
            stage: Stage::NeedsEngine,
            location: RemotePath::root(Section::MyFiles),
            cache: ListingCache::new(CACHE_FOLDERS),
            seq: 0,
            loading: false,
            query,
            sort: SortOrder::default(),
            cut: Vec::new(),
            copying: false,
            invitations: Vec::new(),
            running: Vec::new(),
            next_id: 0,
            cancels: HashMap::new(),
            prefetch: VecDeque::new(),
            prefetching: false,
            store: ListingStore::default_location(),
            save_scheduled: false,
            connecting: false,
            settings: Settings::load(),
            pending_upload: Vec::new(),
        };
        // Solo la instancia principal llega aquí: es seguro limpiar las copias
        // temporales de sesiones anteriores (abrir y subidas protegidas).
        let _ = std::fs::remove_dir_all(Services::open_cache_dir());
        let _ = std::fs::remove_dir_all(local::staging_base());
        model.install_thumbnails();
        if model.drive.is_some()
            && let Some(snapshot) = model.store.load()
        {
            model.cache.restore(snapshot.into_entries());
        }
        model.check_session(&sender);
        let mut widgets = Widgets { ui, list };
        model.render(&mut widgets);
        ComponentParts { model, widgets }
    }

    fn update_with_view(
        &mut self,
        w: &mut Self::Widgets,
        msg: Msg,
        sender: ComponentSender<Self>,
        _root: &Self::Root,
    ) {
        match msg {
            Msg::StatusAction => match self.stage {
                Stage::NeedsEngine => sender.input(Msg::InstallEngine),
                Stage::SignedOut => sender.input(Msg::SignIn),
                Stage::Failed(_) => self.check_session(&sender),
                _ => {}
            },
            Msg::InstallEngine => self.install_engine(&sender),
            Msg::SignIn => self.sign_in(&sender),
            Msg::SignOut => self.sign_out(&sender),
            Msg::OpenSection(section) => {
                w.ui.split.set_show_content(true);
                self.navigate(w, &sender, RemotePath::root(section), false);
            }
            Msg::Up => {
                if let Some(parent) = self.location.parent() {
                    self.navigate(w, &sender, parent, false);
                }
            }
            Msg::Reload => {
                let here = self.location.clone();
                self.navigate(w, &sender, here, true);
                self.refresh_usage(&sender);
            }
            Msg::Activate(pos) => {
                if let Some(item) = w.list.get_visible(pos).map(|i| i.borrow().clone()) {
                    if item.node.kind.is_container() {
                        self.navigate(w, &sender, item.path, false);
                    } else {
                        self.open(w, &sender, &item);
                    }
                }
            }
            Msg::SelectionChanged => {}
            Msg::SearchChanged(text) => {
                *self.query.borrow_mut() = Query::new(&text);
                w.list.notify_filter_changed(0);
            }
            Msg::SortBy(key) => {
                self.sort = if self.sort.key == key {
                    SortOrder {
                        key,
                        ascending: !self.sort.ascending,
                    }
                } else {
                    // Nombre A→Z; tamaño y fecha: lo más grande / reciente primero.
                    SortOrder {
                        key,
                        ascending: key == SortKey::Name,
                    }
                };
                if let Some(nodes) = self.cache.get(&self.location) {
                    self.fill(w, &nodes);
                }
            }
            Msg::NewFolder => {
                if !self.location.section().accepts_uploads() {
                    return;
                }
                let (parent, sender, window) =
                    (self.location.clone(), sender.clone(), self.window.clone());
                relm4::spawn_local(async move {
                    if let Some(name) =
                        dialogs::ask_name(&window, "Carpeta nueva", "Crear", "").await
                    {
                        sender.input(Msg::Run(Action::CreateFolder { parent, name }));
                    }
                });
            }
            Msg::PickUpload { folders } => {
                let (window, sender) = (self.window.clone(), sender.clone());
                relm4::spawn_local(async move {
                    let files = dialogs::pick_files(window.upcast_ref(), folders).await;
                    if !files.is_empty() {
                        sender.input(Msg::Upload(files));
                    }
                });
            }
            Msg::PickProtectedPath => self.pick_protected_path(&sender),
            Msg::Upload(files) => self.check_access(&sender, files),
            Msg::StartUpload(plan) => self.start_upload(w, &sender, plan),
            Msg::OpenSelected => {
                if let [item] = selected(w).as_slice() {
                    self.open(w, &sender, item);
                }
            }
            Msg::DownloadSelected => {
                let items: Vec<RemotePath> = selected(w).into_iter().map(|i| i.path).collect();
                if items.is_empty() {
                    return;
                }
                let (window, sender) = (self.window.clone(), sender.clone());
                relm4::spawn_local(async move {
                    if let Some(dir) =
                        dialogs::pick_folder(window.upcast_ref(), &Services::downloads_dir()).await
                    {
                        // Sin pisar archivos locales: si ya existe, se guarda con otro nombre.
                        sender.input(Msg::Run(Action::Download {
                            items,
                            dir,
                            policy: ConflictPolicy::Rename,
                        }));
                    }
                });
            }
            Msg::LinkSelected => {
                if let [item] = selected(w).as_slice() {
                    self.share(&sender, item);
                }
            }
            Msg::CutSelected | Msg::CopySelected => {
                let copying = matches!(msg, Msg::CopySelected);
                let section = self.location.section();
                let allowed = if copying {
                    section.allows_copy_from()
                } else {
                    section.accepts_uploads()
                };
                let items: Vec<RemotePath> = selected(w).into_iter().map(|i| i.path).collect();
                if allowed && !items.is_empty() {
                    self.cut = items;
                    self.copying = copying;
                    w.list.selection_model.unselect_all();
                }
            }
            Msg::Share(path, command) => self.share_command(&sender, path, command),
            Msg::ShowInvitations => {
                let s = sender.clone();
                invitations::show(&self.window, &self.invitations, move |answer| {
                    s.input(Msg::Run(match answer {
                        invitations::Answer::Accept(uid) => Action::AcceptInvitation(uid),
                        invitations::Answer::Reject(uid) => Action::RejectInvitation(uid),
                    }));
                });
            }
            Msg::NewAlbum => {
                let (sender, window) = (sender.clone(), self.window.clone());
                relm4::spawn_local(async move {
                    if let Some(name) = dialogs::ask_name(&window, "Álbum nuevo", "Crear", "").await
                    {
                        sender.input(Msg::Run(Action::CreateAlbum(name)));
                    }
                });
            }
            Msg::AddToAlbumSelected => {
                let photos: Vec<RemotePath> = selected(w)
                    .into_iter()
                    .filter(|i| !i.node.kind.is_container())
                    .map(|i| i.path)
                    .collect();
                let Some(drive) = self.drive() else { return };
                if photos.is_empty() || self.location.section() != Section::Photos {
                    return;
                }
                sender.oneshot_command(async move {
                    let result = drive.list(&RemotePath::root(Section::Albums)).await;
                    Cmd::AlbumsForAdd { photos, result }
                });
            }
            Msg::CancelCut => self.cut.clear(),
            Msg::Paste => self.paste(w, &sender),
            Msg::RenameSelected => {
                if let [item] = selected(w).as_slice() {
                    let (path, initial) = (item.path.clone(), item.node.display_name().to_owned());
                    let (window, sender) = (self.window.clone(), sender.clone());
                    relm4::spawn_local(async move {
                        if let Some(new_name) =
                            dialogs::ask_name(&window, "Cambiar nombre", "Cambiar", &initial).await
                        {
                            sender.input(Msg::Run(Action::Rename { path, new_name }));
                        }
                    });
                }
            }
            Msg::TrashSelected if self.location.section() == Section::Albums => {
                // En «Álbumes» se borra el álbum (las fotos siguen en «Fotos»).
                if let [item] = selected(w).as_slice()
                    && self.location.is_root()
                {
                    let name = item.node.display_name().to_owned();
                    self.confirm_then(
                        &sender,
                        "¿Borrar el álbum?",
                        format!("Se borrará el álbum «{name}». Las fotos siguen en «Fotos»."),
                        "Borrar",
                        Action::DeleteAlbum(item.path.clone()),
                    );
                }
            }
            Msg::TrashSelected => {
                let items: Vec<RemotePath> = selected(w).into_iter().map(|i| i.path).collect();
                if !items.is_empty() && !self.location.section().is_trash() {
                    self.run(w, &sender, Action::Trash(items));
                }
            }
            Msg::RestoreSelected => {
                let items: Vec<RemotePath> = selected(w).into_iter().map(|i| i.path).collect();
                if !items.is_empty() {
                    self.run(w, &sender, Action::Restore(items));
                }
            }
            Msg::DeleteSelected => {
                let items: Vec<RemotePath> = selected(w).into_iter().map(|i| i.path).collect();
                if items.is_empty() || !self.location.section().is_trash() {
                    return;
                }
                let n = items.len();
                let body = if n == 1 {
                    "El elemento se borrará de Proton Drive y no se podrá recuperar.".to_owned()
                } else {
                    format!(
                        "Los {n} elementos se borrarán de Proton Drive y no se podrán recuperar."
                    )
                };
                self.confirm_then(
                    &sender,
                    "¿Borrar para siempre?",
                    body,
                    "Borrar",
                    Action::DeleteForever(items),
                );
            }
            Msg::EmptyTrash => self.confirm_then(
                &sender,
                "¿Vaciar la papelera?",
                "Todo lo que hay en la papelera se borrará para siempre.".into(),
                "Vaciar",
                Action::EmptyTrash,
            ),
            Msg::Run(action) => self.run(w, &sender, action),
            Msg::FromSystem(paths) => {
                if paths.is_empty() {
                    return;
                }
                self.pending_upload.extend(paths);
                self.flush_pending_upload(w, &sender);
            }
            Msg::PreviewSelected => {
                if let [item] = selected(w).as_slice() {
                    match preview::kind_of(&item.node) {
                        Some(kind) => {
                            let then = AfterFetch::Preview {
                                name: item.node.display_name().to_owned(),
                                kind,
                            };
                            self.fetch_and(w, &sender, item, then);
                        }
                        None if !item.node.kind.is_container() => self.open(w, &sender, item),
                        None => {}
                    }
                }
            }
            Msg::CloseRequested => self.close_requested(),
            Msg::Preferences => self.preferences(&sender),
            Msg::SetSettings(settings) => {
                let thumbs_changed = settings.thumbnails != self.settings.thumbnails;
                self.settings = settings;
                self.settings.save();
                if thumbs_changed {
                    self.install_thumbnails();
                    if let Some(nodes) = self.cache.get(&self.location) {
                        self.fill(w, &nodes);
                    }
                }
            }
            Msg::ShowCached => {
                let here = self.location.clone();
                self.navigate(w, &sender, here, false);
            }
            Msg::CancelTransfer(id) => {
                if let Some(cancel) = self.cancels.remove(&id) {
                    let _ = cancel.send(());
                }
            }
            Msg::Prefetch => {
                self.prefetch_next(&sender);
                return;
            }
            Msg::SaveListings => {
                self.save_listings(&sender);
                return;
            }
            Msg::CheckEngine { manual } => self.check_engine(&sender, manual),
            Msg::About => self.about(),
        }
        self.render(w);
    }

    fn update_cmd_with_view(
        &mut self,
        w: &mut Self::Widgets,
        cmd: Cmd,
        sender: ComponentSender<Self>,
        _root: &Self::Root,
    ) {
        match cmd {
            Cmd::InstallProgress(done, total) => {
                let p = &w.ui.status_progress;
                match total {
                    Some(t) if t > 0 => {
                        p.set_fraction(done as f64 / t as f64);
                        p.set_text(Some(&format!(
                            "{} de {}",
                            format::size(done),
                            format::size(t)
                        )));
                    }
                    _ => {
                        p.pulse();
                        p.set_text(Some(&format::size(done)));
                    }
                }
            }
            Cmd::Installed(result) => {
                self.finish_running(u64::MAX);
                match result {
                    Ok((path, version)) => {
                        self.drive = Some(Services::engine(&path));
                        self.engine_path = Some(path);
                        self.install_thumbnails();
                        self.toast(&format!(
                            "Motor de Proton Drive {version} instalado y verificado"
                        ));
                        if self.stage != Stage::Browsing {
                            self.check_session(&sender);
                        }
                    }
                    Err(e) => {
                        if self.stage == Stage::Installing {
                            self.stage = Stage::NeedsEngine;
                        }
                        self.error_toast(&e);
                    }
                }
            }
            Cmd::ShareStatus { path, name, result } => match result {
                Ok(status) => {
                    let s = sender.clone();
                    share::show(&self.window, &name, &status, move |command| {
                        s.input(Msg::Share(path.clone(), command));
                    });
                }
                Err(e) => self.handle_error(&e),
            },
            Cmd::Invitations(result) => match result {
                Ok(list) => {
                    let new = list.len() > self.invitations.len();
                    self.invitations = list;
                    if new && self.location.section() != Section::SharedWithMe {
                        self.toast("Tienes invitaciones nuevas en «Compartido conmigo»");
                    }
                }
                // No es crítico: se reintenta la próxima vez.
                Err(e) => tracing::debug!("invitaciones: {e}"),
            },
            Cmd::AlbumsForAdd { photos, result } => match result {
                Ok(albums) if albums.is_empty() => {
                    self.toast("Aún no tienes álbumes: crea uno en «Álbumes»");
                }
                Ok(albums) => {
                    let names: Vec<String> =
                        albums.iter().map(|a| a.display_name().to_owned()).collect();
                    let (window, sender) = (self.window.clone(), sender.clone());
                    relm4::spawn_local(async move {
                        let heading = "¿A qué álbum?";
                        if let Some(i) =
                            dialogs::choose_item(&window, heading, "Añadir", &names).await
                            && let Ok(album) = RemotePath::root(Section::Albums).child(&names[i])
                        {
                            sender.input(Msg::Run(Action::AddToAlbum { album, photos }));
                        }
                    });
                }
                Err(e) => self.handle_error(&e),
            },
            Cmd::Session(result) => {
                let optimistic = std::mem::take(&mut self.connecting);
                match result {
                    Ok(true) => {
                        self.stage = Stage::Browsing;
                        let here = self.location.clone();
                        self.navigate(w, &sender, here, true);
                        self.flush_pending_upload(w, &sender);
                        self.refresh_usage(&sender);
                        self.check_invitations(&sender);
                        sender.input(Msg::CheckEngine { manual: false });
                    }
                    Ok(false) => self.forget_account(w),
                    Err(DriveError::EngineMissing) => self.stage = Stage::NeedsEngine,
                    // Sin conexión: se sigue viendo la última copia.
                    Err(e) if optimistic => {
                        self.toast(&format!("Sin conexión ({e}): estás viendo la última copia"));
                    }
                    Err(e) => self.stage = Stage::Failed(e.to_string()),
                }
            }
            Cmd::SignInUrl(url) => {
                if url.starts_with("https://") {
                    self.stage = Stage::SigningIn { url: Some(url) };
                }
            }
            Cmd::SignInDone(result) => match result {
                Ok(()) => self.check_session(&sender),
                Err(e) => {
                    self.stage = Stage::SignedOut;
                    self.error_toast(&e);
                }
            },
            Cmd::SignedOut(result) => {
                if let Err(e) = result {
                    self.error_toast(&e);
                }
                self.forget_account(w);
            }
            Cmd::Listed { seq, path, result } => {
                if seq != self.seq {
                    return; // respuesta de una carpeta que ya no se está viendo
                }
                self.loading = false;
                match result {
                    Ok(mut nodes) => {
                        listing::sort(&mut nodes, self.sort);
                        let nodes: Arc<[Node]> = nodes.into();
                        self.cache.put(path, Arc::clone(&nodes));
                        self.fill(w, &nodes);
                        self.queue_prefetch(&sender, &nodes);
                        self.schedule_save(&sender);
                    }
                    Err(e) => self.handle_error(&e),
                }
            }
            Cmd::Prefetched { path, result } => {
                self.prefetching = false;
                if let Ok(mut nodes) = result {
                    listing::sort(&mut nodes, self.sort);
                    // Si mientras tanto se abrió esa carpeta, se usa ya.
                    let nodes: Arc<[Node]> = nodes.into();
                    if path == self.location && self.loading {
                        self.loading = false;
                        self.seq += 1;
                        self.fill(w, &nodes);
                    }
                    self.cache.put(path, nodes);
                    self.schedule_save(&sender);
                }
                sender.input(Msg::Prefetch);
            }
            Cmd::Progress { id, bytes } => {
                w.ui.transfers.progress(id, bytes);
                return; // solo cambia el panel: sin redibujar el resto
            }
            Cmd::TransferTotal { id, total } => {
                w.ui.transfers.set_total(id, total);
                return;
            }
            Cmd::Saved => return,
            Cmd::Access { parent, scan } => self.decide_upload(w, &sender, parent, scan),
            Cmd::Done { id, result } => {
                self.finish_running(id);
                let was_transfer = self.cancels.remove(&id).is_some();
                w.ui.transfers.finish(id, result.as_ref());
                if was_transfer {
                    self.notify_finished(&result);
                }
                match result {
                    Ok(outcome) => self.apply(w, &sender, outcome),
                    Err(e) => self.handle_error(&e),
                }
            }
            Cmd::Opened { id, result, then } => {
                self.finish_running(id);
                self.cancels.remove(&id);
                let shown = result.as_ref().map(|_| Outcome {
                    message: "Abierto".into(),
                    clipboard: None,
                    partial_failure: false,
                    refresh: Refresh::Nothing,
                    undo: None,
                });
                w.ui.transfers.finish(id, shown.as_ref().map_err(|e| *e));
                match (result, then) {
                    (Ok(path), AfterFetch::Launch) => launch(&self.window, &path),
                    (Ok(path), AfterFetch::Preview { name, kind }) => {
                        preview::show(&self.window, &name, &path, kind);
                    }
                    (Err(DriveError::Cancelled), _) => {}
                    (Err(e), _) => self.handle_error(&e),
                }
            }
            Cmd::Usage(result) => match result {
                Ok(bytes) => {
                    w.ui.usage
                        .set_label(&format!("Mis archivos ocupan {}", format::size(bytes)))
                }
                Err(e) => tracing::info!("espacio usado: {e}"),
            },
            Cmd::EngineUpdate { manual, result } => match result {
                Ok(Some(release)) => {
                    let toast = adw::Toast::builder()
                        .title(format!(
                            "Hay una versión nueva del motor: {}",
                            release.version
                        ))
                        .button_label("Actualizar")
                        .timeout(0)
                        .build();
                    let sender = sender.clone();
                    toast.connect_button_clicked(move |_| sender.input(Msg::InstallEngine));
                    w.ui.toasts.add_toast(toast);
                }
                Ok(None) if manual => self.toast("El motor está al día"),
                Ok(None) => {}
                Err(e) if manual => self.error_toast(&e),
                Err(e) => tracing::info!("comprobación del motor: {e}"),
            },
        }
        self.quit_if_background_done();
        self.render(w);
    }
}

// --- Casos de uso -------------------------------------------------------------

impl App {
    fn drive(&self) -> Option<Arc<dyn DriveService>> {
        self.drive.clone()
    }

    fn check_session(&mut self, sender: &ComponentSender<Self>) {
        let Some(drive) = self.drive() else {
            self.stage = Stage::NeedsEngine;
            return;
        };
        // Con una copia guardada de la carpeta, se enseña ya y se refresca al
        // confirmar la sesión; sin ella, pantalla de «Conectando…».
        if self.stage != Stage::Browsing && self.cache.contains(&self.location) {
            self.stage = Stage::Browsing;
            self.connecting = true;
            sender.input(Msg::ShowCached);
        } else if self.stage != Stage::Browsing {
            self.stage = Stage::Checking;
        }
        sender.oneshot_command(async move { Cmd::Session(drive.is_signed_in().await) });
    }

    fn install_engine(&mut self, sender: &ComponentSender<Self>) {
        if self.running.iter().any(|(id, _)| *id == u64::MAX) {
            return; // ya se está instalando
        }
        if self.stage == Stage::NeedsEngine {
            self.stage = Stage::Installing;
        }
        self.running.push((u64::MAX, "Instalando el motor…".into()));
        let installer = self.services.installer.clone();
        sender.command(move |out, _shutdown| async move {
            let result = async {
                let release = installer.latest().await?;
                let progress_out = out.clone();
                let path = installer
                    .install(&release, move |done, total| {
                        let _ = progress_out.send(Cmd::InstallProgress(done, total));
                    })
                    .await?;
                Ok((path, release.version))
            }
            .await;
            let _ = out.send(Cmd::Installed(result));
        });
    }

    fn check_engine(&self, sender: &ComponentSender<Self>, manual: bool) {
        let (Some(path), installer) = (self.engine_path.clone(), self.services.installer.clone())
        else {
            return;
        };
        sender.oneshot_command(async move {
            let result = async {
                let latest = installer.latest().await?;
                let current = CliInstaller::installed_version(&path)
                    .await
                    .unwrap_or_default();
                Ok(deck_cli::installer::is_newer(&latest.version, &current).then_some(latest))
            }
            .await;
            Cmd::EngineUpdate { manual, result }
        });
    }

    fn sign_in(&mut self, sender: &ComponentSender<Self>) {
        let Some(drive) = self.drive() else { return };
        self.stage = Stage::SigningIn { url: None };
        sender.command(move |out, _shutdown| async move {
            let url_out = out.clone();
            let result = drive
                .sign_in(Box::new(move |url| {
                    let _ = url_out.send(Cmd::SignInUrl(url));
                }))
                .await;
            let _ = out.send(Cmd::SignInDone(result));
        });
    }

    fn sign_out(&self, sender: &ComponentSender<Self>) {
        let Some(drive) = self.drive() else { return };
        let (window, sender) = (self.window.clone(), sender.clone());
        relm4::spawn_local(async move {
            let ok = dialogs::confirm(
                &window,
                "¿Cerrar sesión?",
                "Se borrarán las credenciales y la caché de este equipo.",
                "Cerrar sesión",
                true,
            )
            .await;
            if ok {
                sender.oneshot_command(async move { Cmd::SignedOut(drive.sign_out().await) });
            }
        });
    }

    fn refresh_usage(&self, sender: &ComponentSender<Self>) {
        let Some(drive) = self.drive() else { return };
        sender.oneshot_command(async move {
            Cmd::Usage(drive.folder_size(&RemotePath::root(Section::MyFiles)).await)
        });
    }

    /// Va a una carpeta: con caché, al instante; sin ella (o `force`), la pide.
    fn navigate(
        &mut self,
        w: &mut Widgets,
        sender: &ComponentSender<Self>,
        path: RemotePath,
        force: bool,
    ) {
        let changed = path != self.location;
        self.location = path;
        if changed {
            w.ui.search_entry.set_text("");
            select_section(&w.ui, self.location.section());
        }
        if !force && let Some(nodes) = self.cache.get(&self.location) {
            self.loading = false;
            self.seq += 1;
            self.fill(w, &nodes);
            return;
        }
        let Some(drive) = self.drive() else { return };
        if changed {
            w.list.clear();
        }
        self.loading = true;
        self.seq += 1;
        let (seq, path) = (self.seq, self.location.clone());
        sender.oneshot_command(async move {
            let result = drive.list(&path).await;
            Cmd::Listed { seq, path, result }
        });
    }

    fn fill(&self, w: &mut Widgets, nodes: &[Node]) {
        let mut sorted = nodes.to_vec();
        listing::sort(&mut sorted, self.sort);
        let here = &self.location;
        w.list.clear();
        w.list
            .extend_from_iter(sorted.into_iter().filter_map(|node| {
                let path = here
                    .child(node.path_segment())
                    .or_else(|_| here.child(&node.uid))
                    .ok()?;
                Some(FileItem { node, path })
            }));
    }

    /// Lanza una acción en segundo plano. Las transferencias van al panel; el
    /// resto, al indicador de la cabecera.
    fn run(&mut self, w: &Widgets, sender: &ComponentSender<Self>, action: Action) {
        let Some(drive) = self.drive() else { return };
        let id = self.next_id();
        if action.is_transfer() {
            w.ui.transfers.start(
                id,
                &action.progress_label(),
                self.transfer_total(&action),
                share_target(&action),
            );
            self.spawn_transfer(
                sender,
                id,
                move |watch| async move { action.execute_watched(drive.as_ref(), &watch).await },
                |id, result| Cmd::Done { id, result },
            );
        } else {
            self.running.push((id, action.progress_label()));
            sender.oneshot_command(async move {
                Cmd::Done {
                    id,
                    result: action.execute(drive.as_ref()).await,
                }
            });
        }
    }

    /// Lanza una transferencia cancelable que informa de su progreso; al
    /// terminar, `finish` convierte el resultado en el mensaje de vuelta.
    fn spawn_transfer<T, F, Fut, D>(
        &mut self,
        sender: &ComponentSender<Self>,
        id: u64,
        work: F,
        finish: D,
    ) where
        T: Send + 'static,
        F: FnOnce(TransferWatch) -> Fut + Send + 'static,
        Fut: std::future::Future<Output = DriveResult<T>> + Send + 'static,
        D: FnOnce(u64, DriveResult<T>) -> Cmd + Send + 'static,
    {
        let (cancel, cancelled) = tokio::sync::oneshot::channel::<()>();
        self.cancels.insert(id, cancel);
        sender.command(move |out, _shutdown| async move {
            let (bytes_out, total_out) = (out.clone(), out.clone());
            let watch = TransferWatch::new(move |bytes| {
                let _ = bytes_out.send(Cmd::Progress { id, bytes });
            })
            .with_total(move |total| {
                let _ = total_out.send(Cmd::TransferTotal { id, total });
            });
            // Cancelar suelta el futuro: el proceso del CLI muere con él
            // (kill_on_drop) y una copia temporal se borra al soltarse.
            let result = tokio::select! {
                result = work(watch) => result,
                Ok(()) = cancelled => Err(DriveError::Cancelled),
            };
            let _ = out.send(finish(id, result));
        });
    }

    /// Bytes previstos de una descarga: suma de los archivos elegidos (si hay
    /// carpetas, se desconoce y la barra se mueve sin porcentaje).
    fn transfer_total(&self, action: &Action) -> Option<u64> {
        let Action::Download { items, .. } = action else {
            return None;
        };
        let mut total = 0;
        for item in items {
            let listing = self.cache.peek(&item.parent()?)?;
            let node = listing
                .iter()
                .find(|n| Some(n.path_segment()) == item.name())?;
            if node.kind.is_container() {
                return None;
            }
            total += node.size?;
        }
        Some(total)
    }

    /// Prepara la precarga de las subcarpetas de la carpeta recién listada.
    fn queue_prefetch(&mut self, sender: &ComponentSender<Self>, nodes: &[Node]) {
        let here = &self.location;
        self.prefetch = nodes
            .iter()
            .filter(|n| n.kind.is_container())
            .filter_map(|n| here.child(n.path_segment()).ok())
            .filter(|p| !self.cache.contains(p))
            .take(PREFETCH_MAX)
            .collect();
        if !self.prefetch.is_empty() && !self.prefetching {
            let sender = sender.clone();
            glib::timeout_add_local_once(PREFETCH_DELAY, move || sender.input(Msg::Prefetch));
        }
    }

    /// Lista la siguiente subcarpeta pendiente, de una en una y solo si el
    /// usuario no está esperando un listado.
    fn prefetch_next(&mut self, sender: &ComponentSender<Self>) {
        if self.prefetching || self.loading || self.stage != Stage::Browsing {
            return;
        }
        let Some(drive) = self.drive() else { return };
        let Some(path) = self.prefetch.pop_front() else {
            return;
        };
        if self.cache.contains(&path) {
            sender.input(Msg::Prefetch);
            return;
        }
        self.prefetching = true;
        sender.oneshot_command(async move {
            let result = drive.list(&path).await;
            Cmd::Prefetched { path, result }
        });
    }

    fn schedule_save(&mut self, sender: &ComponentSender<Self>) {
        if !self.save_scheduled {
            self.save_scheduled = true;
            let sender = sender.clone();
            glib::timeout_add_local_once(SAVE_DELAY, move || sender.input(Msg::SaveListings));
        }
    }

    fn save_listings(&mut self, sender: &ComponentSender<Self>) {
        self.save_scheduled = false;
        if self.stage != Stage::Browsing {
            return;
        }
        let (store, snapshot) = (self.store.clone(), Snapshot::new(self.cache.snapshot()));
        sender.oneshot_command(async move {
            let saved = tokio::task::spawn_blocking(move || store.save(&snapshot)).await;
            if let Ok(Err(e)) = saved {
                tracing::warn!("no se pudo guardar la caché de carpetas: {e}");
            }
            Cmd::Saved
        });
    }

    /// Sesión cerrada o caducada: fuera todo lo de la cuenta (también en disco).
    fn forget_account(&mut self, w: &mut Widgets) {
        self.cache.clear();
        self.store.clear();
        let _ = std::fs::remove_dir_all(thumbs::dir());
        self.prefetch.clear();
        self.cut.clear();
        w.list.clear();
        w.ui.usage.set_label("");
        self.stage = Stage::SignedOut;
    }

    fn confirm_then(
        &self,
        sender: &ComponentSender<Self>,
        heading: &'static str,
        body: String,
        label: &'static str,
        action: Action,
    ) {
        let (window, sender) = (self.window.clone(), sender.clone());
        relm4::spawn_local(async move {
            if dialogs::confirm(&window, heading, &body, label, true).await {
                sender.input(Msg::Run(action));
            }
        });
    }

    /// Paso 1 de una subida: qué se puede leer (en segundo plano: una carpeta
    /// grande se recorre entera).
    fn check_access(&mut self, sender: &ComponentSender<Self>, files: Vec<PathBuf>) {
        if self.stage != Stage::Browsing || files.is_empty() {
            return;
        }
        let parent = self.location.clone();
        if !parent.section().accepts_uploads() {
            self.toast(&format!(
                "No se puede subir a «{}»",
                parent.section().label()
            ));
            return;
        }
        sender.oneshot_command(async move {
            let scan = tokio::task::spawn_blocking(move || local::scan(files))
                .await
                .unwrap_or_default();
            Cmd::Access { parent, scan }
        });
    }

    /// Paso 2: repetidos y archivos protegidos.
    fn decide_upload(
        &self,
        w: &Widgets,
        sender: &ComponentSender<Self>,
        parent: RemotePath,
        scan: local::Scan,
    ) {
        let local::Scan {
            readable,
            protected,
            bytes,
        } = scan;
        let existing: std::collections::HashSet<String> = if parent == self.location {
            w.list
                .iter()
                .filter_map(|i| i.borrow().node.name.clone())
                .collect()
        } else {
            Default::default()
        };
        let clashes = readable
            .iter()
            .chain(&protected)
            .filter(|f| {
                f.file_name()
                    .is_some_and(|n| existing.contains(&*n.to_string_lossy()))
            })
            .count();
        let (window, sender) = (self.window.clone(), sender.clone());
        relm4::spawn_local(async move {
            let policy = if clashes == 0 {
                ConflictPolicy::Skip
            } else {
                match dialogs::choose_conflict(&window, clashes).await {
                    Some(p) => p,
                    None => return,
                }
            };
            let mut plan = UploadPlan {
                readable,
                protected,
                parent,
                policy,
                bytes,
            };
            if !plan.protected.is_empty() {
                match dialogs::ask_protected(&window, &plan.protected, !plan.readable.is_empty())
                    .await
                {
                    Some(ProtectedChoice::Elevate) => {}
                    Some(ProtectedChoice::SkipProtected) => plan.protected.clear(),
                    None => return,
                }
            }
            if !plan.readable.is_empty() || !plan.protected.is_empty() {
                sender.input(Msg::StartUpload(plan));
            }
        });
    }

    /// Paso 3: preparar lo protegido (contraseña), subir y limpiar.
    fn start_upload(&mut self, w: &Widgets, sender: &ComponentSender<Self>, plan: UploadPlan) {
        let Some(drive) = self.drive() else { return };
        if !plan.protected.is_empty() && !local::helper_available() {
            self.toast("Para subir archivos protegidos instala Drive Deck desde su paquete .deb");
            return;
        }
        let count = plan.readable.len() + plan.protected.len();
        let upload = Action::Upload {
            files: Vec::new(),
            parent: plan.parent.clone(),
            policy: plan.policy,
        };
        let label = if plan.protected.is_empty() {
            upload_label(&plan.readable, count)
        } else {
            format!("{} (con permisos)", upload_label(&plan.protected, count))
        };
        let share = (count == 1)
            .then(|| plan.readable.first().or(plan.protected.first()))
            .flatten()
            .and_then(|p| plan.parent.child(&p.file_name()?.to_string_lossy()).ok());
        let id = self.next_id();
        // Lo protegido aún no se puede medir: el total se completa tras copiarlo.
        let known = plan.protected.is_empty().then_some(plan.bytes);
        w.ui.transfers.start(id, &label, known, share);
        let work = move |watch: TransferWatch| async move {
            // La copia vive hasta que termina la subida y se borra al soltarla
            // (también si se cancela: el futuro se suelta con ella dentro).
            let staging = if plan.protected.is_empty() {
                None
            } else {
                let staged = local::stage(&plan.protected).await?;
                let copies = staged.paths.clone();
                let extra = tokio::task::spawn_blocking(move || local::total_size(&copies))
                    .await
                    .unwrap_or(0);
                watch.set_total(plan.bytes + extra);
                Some(staged)
            };
            let mut files = plan.readable;
            files.extend(staging.iter().flat_map(|s| s.paths.iter().cloned()));
            let Action::Upload { parent, policy, .. } = upload else {
                unreachable!()
            };
            let outcome = Action::Upload {
                files,
                parent,
                policy,
            }
            .execute_watched(drive.as_ref(), &watch)
            .await;
            drop(staging);
            outcome
        };
        self.spawn_transfer(sender, id, work, |id, result| Cmd::Done { id, result });
    }

    fn pick_protected_path(&self, sender: &ComponentSender<Self>) {
        if !self.location.section().accepts_uploads() {
            return;
        }
        let (window, sender) = (self.window.clone(), sender.clone());
        relm4::spawn_local(async move {
            let Some(text) = dialogs::ask_text(
                &window,
                TextRequest {
                    heading: "Subir desde una ruta protegida",
                    body: Some(
                        "Escribe la ruta completa de un archivo o carpeta que tu usuario no puede abrir \
                         (por ejemplo, /etc/nginx o /root/notas). Se te pedirá la contraseña del equipo.",
                    ),
                    confirm: "Subir",
                    placeholder: "/ruta/completa",
                    ..Default::default()
                },
            )
            .await
            else {
                return;
            };
            let path = PathBuf::from(text);
            if !path.is_absolute() || !local::exists_privileged(&path) {
                dialogs::confirm(
                    &window,
                    "Ruta no encontrada",
                    &format!("No existe «{}».", path.display()),
                    "Entendido",
                    false,
                )
                .await;
                return;
            }
            sender.input(Msg::Upload(vec![path]));
        });
    }

    fn paste(&mut self, w: &Widgets, sender: &ComponentSender<Self>) {
        let target = self.location.clone();
        if !target.section().accepts_uploads() {
            self.toast("Abre la carpeta de destino en «Mis archivos» o «Dispositivos»");
            return;
        }
        if self
            .cut
            .iter()
            .all(|p| p.parent().as_ref() == Some(&target))
        {
            self.toast("Ya están en esta carpeta");
            return;
        }
        if self
            .cut
            .iter()
            .any(|p| p.section() == target.section() && target.segments().starts_with(p.segments()))
        {
            self.toast("No se puede mover una carpeta dentro de sí misma");
            return;
        }
        let items = std::mem::take(&mut self.cut);
        let action = if std::mem::take(&mut self.copying) {
            Action::Copy { items, target }
        } else {
            Action::Move { items, target }
        };
        self.run(w, sender, action);
    }

    /// Abre «Compartir» con el estado actual del elemento.
    fn share(&self, sender: &ComponentSender<Self>, item: &FileItem) {
        let Some(drive) = self.drive() else { return };
        let (path, name) = (item.path.clone(), item.node.display_name().to_owned());
        sender.oneshot_command(async move {
            let result = drive.share_status(&path).await;
            Cmd::ShareStatus { path, name, result }
        });
    }

    fn share_command(
        &mut self,
        sender: &ComponentSender<Self>,
        path: RemotePath,
        command: ShareCommand,
    ) {
        let action = match command {
            ShareCommand::CopyLink(url) => {
                self.window.clipboard().set_text(&url);
                self.toast("Enlace copiado al portapapeles");
                return;
            }
            ShareCommand::SaveLink(settings) => Action::SetLink { path, settings },
            ShareCommand::RemoveLink => Action::RemovePublicLink(path),
            ShareCommand::Invite {
                emails,
                role,
                message,
            } => Action::Invite {
                path,
                emails,
                role,
                message,
            },
            ShareCommand::RemoveMember(email) => {
                self.confirm_then(
                    sender,
                    "¿Quitar el acceso?",
                    format!("{email} dejará de poder abrirlo."),
                    "Quitar",
                    Action::RemoveMember { path, email },
                );
                return;
            }
        };
        sender.input(Msg::Run(action));
    }

    /// Invitaciones recibidas (barato: va por la sesión del CLI).
    fn check_invitations(&self, sender: &ComponentSender<Self>) {
        let Some(drive) = self.drive() else { return };
        sender.oneshot_command(async move { Cmd::Invitations(drive.invitations().await) });
    }

    /// Abre un archivo con la app predeterminada.
    fn open(&mut self, w: &Widgets, sender: &ComponentSender<Self>, item: &FileItem) {
        self.fetch_and(w, sender, item, AfterFetch::Launch);
    }

    /// Trae un archivo para verlo (abrir o vista previa). Si ya se descargó en
    /// esta sesión y no ha cambiado, al instante. Si es pequeño, por la sesión
    /// abierta; si es grande, por el panel de transferencias (con progreso y
    /// cancelable).
    fn fetch_and(
        &mut self,
        w: &Widgets,
        sender: &ComponentSender<Self>,
        item: &FileItem,
        then: AfterFetch,
    ) {
        let (Some(drive), Some(name)) = (self.drive(), item.node.name.clone()) else {
            self.toast("Este archivo no se puede abrir (nombre no disponible)");
            return;
        };
        let dir = Services::open_cache_dir().join(item.node.uid.replace(['/', '~', '='], "_"));
        let target = dir.join(&name);
        let cached = std::fs::metadata(&target).ok().map(|m| m.len());
        if cached.is_some() && cached == item.node.size {
            let id = self.next_id();
            self.update_cmd_opened(sender, id, Ok(target), then);
            return;
        }
        let path = item.path.clone();
        let id = self.next_id();
        let finish = move |id, result| Cmd::Opened { id, result, then };
        match item.node.size {
            Some(size) if size <= QUICK_OPEN_MAX => {
                self.running.push((id, format!("Abriendo «{name}»…")));
                sender.oneshot_command(async move {
                    let result = async {
                        tokio::fs::create_dir_all(&dir).await?;
                        downloaded(drive.fetch(&path, &dir).await?, target)
                    }
                    .await;
                    finish(id, result)
                });
            }
            size => {
                w.ui.transfers
                    .start(id, &format!("Abriendo «{name}»"), size, None);
                self.spawn_transfer(
                    sender,
                    id,
                    move |watch| async move {
                        tokio::fs::create_dir_all(&dir).await?;
                        let summary = drive
                            .download(
                                std::slice::from_ref(&path),
                                &dir,
                                ConflictPolicy::Replace,
                                &watch,
                            )
                            .await?;
                        downloaded(summary, target)
                    },
                    finish,
                );
            }
        }
    }

    /// Un archivo ya local: se trata como si acabara de descargarse.
    fn update_cmd_opened(
        &self,
        sender: &ComponentSender<Self>,
        id: u64,
        result: DriveResult<PathBuf>,
        then: AfterFetch,
    ) {
        sender.oneshot_command(async move { Cmd::Opened { id, result, then } });
    }

    /// Sube lo recibido del sistema a la carpeta abierta (o a Mis archivos si
    /// en esta no se puede subir). Si aún no hay sesión, espera a tenerla.
    fn flush_pending_upload(&mut self, w: &mut Widgets, sender: &ComponentSender<Self>) {
        if self.stage != Stage::Browsing || self.connecting || self.pending_upload.is_empty() {
            return;
        }
        if !self.location.section().accepts_uploads() {
            self.navigate(w, sender, RemotePath::root(Section::MyFiles), false);
        }
        let files = std::mem::take(&mut self.pending_upload);
        let target = self
            .location
            .name()
            .unwrap_or(self.location.section().label())
            .to_owned();
        self.toast(&format!("Se subirá a «{target}»"));
        self.check_access(sender, files);
    }

    /// Cerrar con transferencias en curso: la ventana se oculta y la app sale
    /// sola al terminar (si así está configurado). Si no, sale ya.
    fn close_requested(&mut self) {
        let busy = !self.cancels.is_empty();
        if busy && self.settings.finish_in_background {
            self.window.set_visible(false);
            self.send_notification(
                "Drive Deck sigue en segundo plano",
                "Las transferencias continúan; se cerrará sola al terminar.",
            );
            return;
        }
        self.save_now();
        relm4::main_application().quit();
    }

    /// Con la ventana oculta y nada en curso, la app termina.
    fn quit_if_background_done(&mut self) {
        if !self.window.is_visible() && self.cancels.is_empty() {
            self.save_now();
            relm4::main_application().quit();
        }
    }

    fn save_now(&self) {
        if self.stage == Stage::Browsing
            && let Err(e) = self.store.save(&Snapshot::new(self.cache.snapshot()))
        {
            tracing::warn!("no se pudo guardar la caché de carpetas: {e}");
        }
    }

    /// Aviso del sistema al terminar una transferencia sin estar mirando.
    fn notify_finished(&self, result: &DriveResult<Outcome>) {
        if !self.settings.notifications || self.window.is_active() {
            return;
        }
        match result {
            Ok(o) if o.partial_failure => {
                self.send_notification("Transferencia con errores", &o.message)
            }
            Ok(o) => self.send_notification("Transferencia terminada", &o.message),
            Err(DriveError::Cancelled) => {}
            Err(e) => self.send_notification("La transferencia falló", &e.to_string()),
        }
    }

    fn send_notification(&self, title: &str, body: &str) {
        let n = gio::Notification::new(title);
        n.set_body(Some(body));
        n.set_default_action("app.activate");
        relm4::main_application().send_notification(None, &n);
    }

    /// Activa las miniaturas con su propio motor (no compite con la navegación).
    fn install_thumbnails(&self) {
        let service = match (&self.engine_path, self.settings.thumbnails) {
            (Some(path), true) => Some(thumbs::Thumbnails::new(Services::engine(path))),
            _ => None,
        };
        thumbs::install(service);
    }

    fn preferences(&self, sender: &ComponentSender<Self>) {
        let page = adw::PreferencesPage::new();
        let group = adw::PreferencesGroup::builder().title("General").build();
        let current = self.settings.clone();
        let switch = |title: &str, subtitle: &str, active: bool| {
            let row = adw::SwitchRow::builder()
                .title(title)
                .subtitle(subtitle)
                .active(active)
                .build();
            group.add(&row);
            row
        };
        let thumbs_row = switch(
            "Miniaturas de imágenes",
            "Descarga cada imagen una vez para mostrarla en pequeño",
            current.thumbnails,
        );
        let background_row = switch(
            "Terminar transferencias al cerrar",
            "Si cierras la ventana con algo en curso, sigue en segundo plano y se cierra al acabar",
            current.finish_in_background,
        );
        let notify_row = switch(
            "Avisos del sistema",
            "Avisar al terminar una transferencia si no estás mirando la ventana",
            current.notifications,
        );
        page.add(&group);
        let dialog = adw::PreferencesDialog::builder()
            .title("Preferencias")
            .build();
        dialog.add(&page);
        let sender = sender.clone();
        let read = move || Settings {
            thumbnails: thumbs_row.is_active(),
            finish_in_background: background_row.is_active(),
            notifications: notify_row.is_active(),
        };
        dialog.connect_closed(move |_| sender.input(Msg::SetSettings(read())));
        dialog.present(Some(&self.window));
    }

    fn apply(&mut self, w: &mut Widgets, sender: &ComponentSender<Self>, outcome: Outcome) {
        if let Some(text) = &outcome.clipboard {
            self.window.clipboard().set_text(text);
        }
        let toast = adw::Toast::builder()
            .title(glib::markup_escape_text(&outcome.message))
            .timeout(if outcome.partial_failure { 0 } else { 4 })
            .build();
        if let Some(undo) = outcome.undo {
            toast.set_button_label(Some("Deshacer"));
            let sender = sender.clone();
            toast.connect_button_clicked(move |_| sender.input(Msg::Run((*undo).clone())));
        }
        w.ui.toasts.add_toast(toast);
        let changed = outcome.refresh != Refresh::Nothing;
        let stale = match outcome.refresh {
            Refresh::Nothing => false,
            Refresh::Everything => {
                self.cache.clear();
                true
            }
            Refresh::Folders(folders) => {
                folders.iter().for_each(|f| self.cache.invalidate(f));
                folders.contains(&self.location)
            }
        };
        if stale {
            let here = self.location.clone();
            self.navigate(w, sender, here, true);
            self.refresh_usage(sender);
        }
        if changed {
            self.schedule_save(sender);
        }
    }

    fn handle_error(&mut self, e: &DriveError) {
        match e {
            DriveError::AuthRequired => {
                self.cache.clear();
                self.stage = Stage::SignedOut;
            }
            DriveError::EngineMissing => {
                self.drive = None;
                self.stage = Stage::NeedsEngine;
            }
            _ => self.error_toast(e),
        }
    }

    fn next_id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }

    fn finish_running(&mut self, id: u64) {
        self.running.retain(|(i, _)| *i != id);
    }

    fn toast(&self, text: &str) {
        if let Some(overlay) = self.window.content().and_downcast::<adw::ToastOverlay>() {
            overlay.add_toast(adw::Toast::new(&glib::markup_escape_text(text)));
        }
    }

    fn error_toast(&self, e: &DriveError) {
        if let Some(overlay) = self.window.content().and_downcast::<adw::ToastOverlay>() {
            let toast = adw::Toast::builder()
                .title(glib::markup_escape_text(&format!("Error: {e}")))
                .timeout(8)
                .build();
            overlay.add_toast(toast);
        }
    }

    fn about(&self) {
        adw::AboutDialog::builder()
            .application_name("Drive Deck")
            .application_icon(crate::APP_ID)
            .version(env!("CARGO_PKG_VERSION"))
            .developer_name("Hades0413")
            .license_type(gtk::License::Gpl30)
            .website(REPO_URL)
            .issue_url(format!("{REPO_URL}/issues"))
            .comments(
                "Cliente de escritorio para Proton Drive construido sobre el CLI oficial.\n\
                 Proyecto independiente: no está afiliado ni respaldado por Proton AG.",
            )
            .build()
            .present(Some(&self.window));
    }
}

// --- Presentación ------------------------------------------------------------

impl App {
    fn render(&self, w: &mut Widgets) {
        let ui = &w.ui;
        let browsing = self.stage == Stage::Browsing;
        ui.stack.set_visible_child_name(if browsing {
            page::BROWSER
        } else {
            page::STATUS
        });
        if !browsing {
            self.render_status(ui);
            return;
        }

        let section = self.location.section();
        let title = self.location.name().unwrap_or(section.label());
        ui.title.set_title(title);
        ui.title.set_subtitle(
            &self.location.breadcrumbs()[..self.location.segments().len()].join(" › "),
        );
        ui.content_page.set_title(title);
        ui.back.set_sensitive(!self.location.is_root());
        for name in UPLOAD_ACTIONS {
            if let Some(action) = self
                .window
                .lookup_action(name)
                .and_downcast::<gio::SimpleAction>()
            {
                action.set_enabled(section.accepts_uploads());
            }
        }
        for h in &ui.sort_headers {
            let active = h.key == self.sort.key;
            h.arrow.set_visible(active);
            h.arrow.set_icon_name(Some(if self.sort.ascending {
                "pan-up-symbolic"
            } else {
                "pan-down-symbolic"
            }));
        }

        let empty = w.list.is_empty();
        let filtered_empty = !empty && w.list.get_visible(0).is_none();
        let content = if self.loading && empty {
            page::LOADING
        } else if empty || filtered_empty {
            page::EMPTY
        } else {
            page::LIST
        };
        ui.content.set_visible_child_name(content);
        ui.columns.set_visible(content == page::LIST);
        if content == page::EMPTY {
            let (icon, title, text) = if filtered_empty {
                (
                    "system-search-symbolic",
                    "Sin resultados",
                    "Ningún nombre coincide con el filtro",
                )
            } else if section.is_trash() {
                ("user-trash-symbolic", "La papelera está vacía", "")
            } else if section == Section::SharedWithMe && self.location.is_root() {
                (
                    section.icon(),
                    "Nadie ha compartido nada contigo",
                    "Lo que otras personas compartan contigo aparecerá aquí",
                )
            } else if section == Section::Albums && self.location.is_root() {
                (
                    section.icon(),
                    "Aún no tienes álbumes",
                    "Crea uno con «Nuevo» › «Álbum nuevo»",
                )
            } else if section.accepts_uploads() {
                (
                    "folder-symbolic",
                    "Carpeta vacía",
                    "Arrastra archivos y carpetas aquí o usa el botón «Nuevo»",
                )
            } else {
                (section.icon(), "No hay nada aquí", "")
            };
            ui.empty.set(icon, title, text);
        }

        let busy = !self.running.is_empty() || self.connecting;
        ui.busy.set_visible(busy);
        ui.busy.set_spinning(busy);
        ui.busy_label.set_visible(busy);
        if self.running.is_empty() && self.connecting {
            ui.busy_label.set_label("Conectando…");
        } else if let Some((_, label)) = self.running.last() {
            let extra = self.running.len() - 1;
            ui.busy_label.set_label(&if extra > 0 {
                format!("{label} (+{extra})")
            } else {
                label.clone()
            });
        }

        ui.paste_banner.set_revealed(!self.cut.is_empty());
        if !self.cut.is_empty() {
            let n = self.cut.len();
            let (verb, button) = if self.copying {
                ("copiar", "Copiar aquí")
            } else {
                ("mover", "Mover aquí")
            };
            ui.paste_banner.set_button_label(Some(button));
            ui.paste_banner.set_title(&format!(
                "{} para {verb} · abre la carpeta de destino · Esc cancela",
                if n == 1 {
                    "1 elemento".to_owned()
                } else {
                    format!("{n} elementos")
                }
            ));
        }
        ui.trash_banner.set_revealed(section.is_trash() && !empty);
        let invited = self.invitations.len();
        ui.invite_banner
            .set_revealed(section == Section::SharedWithMe && invited > 0);
        if invited > 0 {
            ui.invite_banner.set_title(&if invited == 1 {
                "Tienes 1 invitación pendiente".to_owned()
            } else {
                format!("Tienes {invited} invitaciones pendientes")
            });
        }
        self.render_selection(ui, &selected(w));
    }

    fn render_selection(&self, ui: &Layout, sel: &[FileItem]) {
        let n = sel.len();
        let section = self.location.section();
        let in_trash = section.is_trash();
        let single_file = n == 1 && !sel[0].node.kind.is_container();
        ui.action_bar.set_revealed(n > 0);
        ui.selection_label.set_label(&if n == 1 {
            "1 seleccionado".to_owned()
        } else {
            format!("{n} seleccionados")
        });
        // Los álbumes solo se ven y se borran (sus fotos se gestionan en «Fotos»).
        let albums = section == Section::Albums;
        let normal = !in_trash && !albums;
        ui.btn_restore.set_visible(in_trash);
        ui.btn_delete.set_visible(in_trash);
        ui.btn_open.set_visible(normal && single_file);
        ui.btn_preview
            .set_visible(normal && n == 1 && preview::kind_of(&sel[0].node).is_some());
        ui.btn_download.set_visible(normal);
        ui.btn_link.set_visible(normal && n == 1);
        ui.btn_cut.set_visible(normal && section.accepts_uploads());
        ui.btn_copy
            .set_visible(normal && section.allows_copy_from());
        ui.btn_album.set_visible(
            section == Section::Photos && sel.iter().any(|i| !i.node.kind.is_container()),
        );
        ui.btn_rename.set_visible(normal && n == 1);
        ui.btn_trash
            .set_visible(normal || (albums && n == 1 && self.location.is_root()));
        ui.btn_trash.set_tooltip_text(Some(if albums {
            "Borrar el álbum"
        } else {
            "Mover a la papelera (Supr)"
        }));
    }

    fn render_status(&self, ui: &Layout) {
        let (icon, title, text, button): (&str, &str, String, Option<&str>) = match &self.stage {
            Stage::NeedsEngine => (
                "folder-remote-symbolic",
                "Bienvenido a Drive Deck",
                "Drive Deck usa el CLI oficial de Proton Drive como motor. Se descarga de proton.me, \
                 se comprueba su firma SHA-512 y se instala solo para tu usuario (sin sudo)."
                    .into(),
                Some("Instalar el motor"),
            ),
            Stage::Installing => ("folder-download-symbolic", "Instalando el motor…", "Descargando de proton.me y verificando.".into(), None),
            Stage::Checking => ("content-loading-symbolic", "Conectando…", String::new(), None),
            Stage::SignedOut => (
                "system-lock-screen-symbolic",
                "Inicia sesión en Proton Drive",
                "Se abrirá tu navegador para iniciar sesión de forma segura. Drive Deck no ve tu \
                 contraseña: la sesión la guarda el CLI oficial en el llavero del sistema."
                    .into(),
                Some("Iniciar sesión"),
            ),
            Stage::SigningIn { .. } => (
                "web-browser-symbolic",
                "Termina de iniciar sesión en el navegador",
                "Cuando completes el inicio de sesión, Drive Deck se abrirá solo.".into(),
                None,
            ),
            Stage::Failed(e) => ("network-offline-symbolic", "No se pudo conectar", e.clone(), Some("Reintentar")),
            Stage::Browsing => unreachable!(),
        };
        ui.status.set(icon, title, &text);
        ui.status_button.set_visible(button.is_some());
        if let Some(label) = button {
            ui.status_button.set_label(label);
        }
        ui.status_progress
            .set_visible(self.stage == Stage::Installing);
        match &self.stage {
            Stage::SigningIn { url: Some(url) } => {
                ui.status_link.set_uri(url);
                ui.status_link.set_visible(true);
            }
            _ => ui.status_link.set_visible(false),
        }
    }
}

// --- Utilidades --------------------------------------------------------------

fn selected(w: &Widgets) -> Vec<FileItem> {
    let model = &w.list.selection_model;
    (0..model.n_items())
        .filter(|&i| model.is_selected(i))
        .filter_map(|i| w.list.get_visible(i).map(|item| item.borrow().clone()))
        .collect()
}

/// Elemento remoto que se podrá compartir al terminar (subida de uno solo).
fn share_target(action: &Action) -> Option<RemotePath> {
    match action {
        Action::Upload { files, parent, .. } if files.len() == 1 => {
            parent.child(&files[0].file_name()?.to_string_lossy()).ok()
        }
        _ => None,
    }
}

fn upload_label(files: &[PathBuf], count: usize) -> String {
    match (files.first().and_then(|f| f.file_name()), count) {
        (Some(name), 1) => format!("Subiendo «{}»", name.to_string_lossy()),
        _ => format!("Subiendo {count} elementos"),
    }
}

/// Comprueba el resumen de una descarga de un archivo y devuelve dónde quedó.
fn downloaded(summary: deck_core::TransferSummary, target: PathBuf) -> DriveResult<PathBuf> {
    match summary.failures.first() {
        Some(f) => Err(DriveError::Engine(f.error.clone())),
        None => Ok(target),
    }
}

fn launch(window: &adw::ApplicationWindow, path: &std::path::Path) {
    let file = gio::File::for_path(path);
    gtk::FileLauncher::new(Some(&file)).launch(Some(window), gio::Cancellable::NONE, |r| {
        if let Err(e) = r {
            tracing::warn!("no se pudo abrir: {e}");
        }
    });
}

fn select_section(ui: &Layout, section: Section) {
    let index = Section::ALL.iter().position(|s| *s == section).unwrap_or(0);
    if let Some(row) = ui.sections.row_at_index(i32::try_from(index).unwrap_or(0)) {
        ui.sections.select_row(Some(&row));
    }
}

/// Conecta señales, acciones de ventana, atajos y arrastrar y soltar.
fn connect(
    window: &adw::ApplicationWindow,
    ui: &Layout,
    list: &TypedListView<FileItem, gtk::MultiSelection>,
    sender: &ComponentSender<App>,
) {
    let on = |button: &gtk::Button, msg: Msg| {
        let sender = sender.clone();
        button.connect_clicked(move |_| sender.input(msg.clone()));
    };
    on(&ui.status_button, Msg::StatusAction);
    on(&ui.back, Msg::Up);
    on(&ui.btn_open, Msg::OpenSelected);
    on(&ui.btn_preview, Msg::PreviewSelected);
    let s = sender.clone();
    window.connect_close_request(move |_| {
        s.input(Msg::CloseRequested);
        glib::Propagation::Stop
    });
    on(&ui.btn_download, Msg::DownloadSelected);
    on(&ui.btn_link, Msg::LinkSelected);
    on(&ui.btn_cut, Msg::CutSelected);
    on(&ui.btn_copy, Msg::CopySelected);
    on(&ui.btn_album, Msg::AddToAlbumSelected);
    on(&ui.btn_rename, Msg::RenameSelected);
    on(&ui.btn_trash, Msg::TrashSelected);
    on(&ui.btn_restore, Msg::RestoreSelected);
    on(&ui.btn_delete, Msg::DeleteSelected);
    for h in &ui.sort_headers {
        on(&h.button, Msg::SortBy(h.key));
    }

    let s = sender.clone();
    ui.transfers
        .connect_share(move |path| s.input(Msg::Run(Action::PublicLink(path))));
    let s = sender.clone();
    ui.transfers
        .connect_cancel(move |id| s.input(Msg::CancelTransfer(id)));
    let s = sender.clone();
    ui.paste_banner
        .connect_button_clicked(move |_| s.input(Msg::Paste));
    let s = sender.clone();
    ui.invite_banner
        .connect_button_clicked(move |_| s.input(Msg::ShowInvitations));
    let s = sender.clone();
    ui.trash_banner
        .connect_button_clicked(move |_| s.input(Msg::EmptyTrash));
    let s = sender.clone();
    ui.sections.connect_row_activated(move |_, row| {
        let index = usize::try_from(row.index()).unwrap_or(0);
        s.input(Msg::OpenSection(
            Section::ALL[index.min(Section::ALL.len() - 1)],
        ));
    });
    select_section(ui, Section::MyFiles);
    // Empezar a escribir con la lista enfocada abre el filtro.
    ui.search_bar.set_key_capture_widget(Some(&list.view));
    let s = sender.clone();
    ui.search_entry
        .connect_search_changed(move |e| s.input(Msg::SearchChanged(e.text().into())));
    let s = sender.clone();
    list.view
        .connect_activate(move |_, pos| s.input(Msg::Activate(pos)));
    let s = sender.clone();
    list.selection_model
        .connect_selection_changed(move |_, _, _| s.input(Msg::SelectionChanged));

    // Arrastrar archivos desde el gestor de archivos a la ventana = subir.
    let drop = gtk::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY);
    let s = sender.clone();
    drop.connect_drop(move |_, value, _, _| match value.get::<gdk::FileList>() {
        Ok(files) => {
            let paths: Vec<PathBuf> = files
                .files()
                .iter()
                .filter_map(gio::prelude::FileExt::path)
                .collect();
            if !paths.is_empty() {
                s.input(Msg::Upload(paths));
            }
            true
        }
        Err(_) => false,
    });
    ui.content.add_controller(drop);

    // Acciones de ventana (menús) con su atajo global.
    let global: [(&str, Msg, &[&str]); 19] = [
        ("preferences", Msg::Preferences, &["<Control>comma"]),
        ("preview", Msg::PreviewSelected, &[]),
        (
            "upload-files",
            Msg::PickUpload { folders: false },
            &["<Control>u"],
        ),
        ("upload-folders", Msg::PickUpload { folders: true }, &[]),
        ("upload-protected", Msg::PickProtectedPath, &[]),
        ("new-folder", Msg::NewFolder, &["<Control><Shift>n"]),
        ("reload", Msg::Reload, &["F5", "<Control>r"]),
        ("check-engine", Msg::CheckEngine { manual: true }, &[]),
        ("sign-out", Msg::SignOut, &[]),
        ("about", Msg::About, &[]),
        ("up", Msg::Up, &["<Alt>Up"]),
        ("download", Msg::DownloadSelected, &["<Control>s"]),
        ("rename", Msg::RenameSelected, &[]),
        ("trash", Msg::TrashSelected, &[]),
        ("cut", Msg::CutSelected, &[]),
        ("copy", Msg::CopySelected, &[]),
        ("new-album", Msg::NewAlbum, &[]),
        ("paste", Msg::Paste, &[]),
        ("cancel-cut", Msg::CancelCut, &[]),
    ];
    let app = relm4::main_application();
    for (name, msg, accels) in global {
        let action = gio::SimpleAction::new(name, None);
        let s = sender.clone();
        action.connect_activate(move |_, _| s.input(msg.clone()));
        window.add_action(&action);
        if !accels.is_empty() {
            app.set_accels_for_action(&format!("win.{name}"), accels);
        }
    }
    let search = ui.search_toggle.clone();
    let find = gio::SimpleAction::new("find", None);
    find.connect_activate(move |_, _| search.set_active(!search.is_active()));
    window.add_action(&find);
    app.set_accels_for_action("win.find", &["<Control>f"]);

    // Atajos que solo valen con el foco en la lista: así Supr, Ctrl+X/V,
    // Esc o Retroceso siguen funcionando con normalidad en los campos de texto.
    let local = gtk::ShortcutController::new();
    for (accel, action) in [
        ("F2", "win.rename"),
        ("Delete", "win.trash"),
        ("<Control>x", "win.cut"),
        ("<Control>c", "win.copy"),
        ("<Control>v", "win.paste"),
        ("Escape", "win.cancel-cut"),
        ("BackSpace", "win.up"),
        ("space", "win.preview"),
    ] {
        local.add_shortcut(gtk::Shortcut::new(
            gtk::ShortcutTrigger::parse_string(accel),
            Some(gtk::NamedAction::new(action)),
        ));
    }
    list.view.add_controller(local);
}
