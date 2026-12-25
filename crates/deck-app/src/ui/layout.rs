//! Construcción de la ventana: solo estructura, sin lógica. La ventana
//! (`window.rs`) conecta las señales y decide qué se muestra.

use deck_core::Section;
use deck_core::listing::SortKey;
use relm4::adw::{self, prelude::*};
use relm4::gtk;

use super::info_page::InfoPage;
use super::transfers::TransfersPanel;

/// Páginas de las pilas.
pub mod page {
    pub const STATUS: &str = "status";
    pub const BROWSER: &str = "browser";
    pub const LIST: &str = "list";
    pub const EMPTY: &str = "empty";
    pub const LOADING: &str = "loading";
}

/// Anchos de las columnas Modificado y Tamaño (cabecera y filas comparten valor).
pub const DATE_WIDTH: i32 = 150;
pub const SIZE_WIDTH: i32 = 90;

#[derive(Debug)]
pub struct SortHeader {
    pub key: SortKey,
    pub button: gtk::Button,
    pub arrow: gtk::Image,
}

#[derive(Debug)]
pub struct Layout {
    pub toasts: adw::ToastOverlay,
    pub stack: gtk::Stack,
    // Pantalla de estado (instalar motor, iniciar sesión…)
    pub status: InfoPage,
    pub status_button: gtk::Button,
    pub status_progress: gtk::ProgressBar,
    pub status_link: gtk::LinkButton,
    // Barra lateral
    pub split: adw::NavigationSplitView,
    pub sections: gtk::ListBox,
    pub usage: gtk::Label,
    // Contenido
    pub content_page: adw::NavigationPage,
    pub back: gtk::Button,
    pub title: adw::WindowTitle,
    pub search_toggle: gtk::ToggleButton,
    pub search_bar: gtk::SearchBar,
    pub search_entry: gtk::SearchEntry,
    pub busy: gtk::Spinner,
    pub busy_label: gtk::Label,
    pub columns: gtk::Box,
    pub sort_headers: Vec<SortHeader>,
    pub content: gtk::Stack,
    pub list_scroller: gtk::ScrolledWindow,
    pub empty: InfoPage,
    pub transfers: TransfersPanel,
    pub paste_banner: adw::Banner,
    pub invite_banner: adw::Banner,
    pub trash_banner: adw::Banner,
    pub action_bar: gtk::ActionBar,
    pub selection_label: gtk::Label,
    pub btn_open: gtk::Button,
    pub btn_preview: gtk::Button,
    pub btn_download: gtk::Button,
    pub btn_link: gtk::Button,
    pub btn_cut: gtk::Button,
    pub btn_copy: gtk::Button,
    pub btn_album: gtk::Button,
    pub btn_rename: gtk::Button,
    pub btn_trash: gtk::Button,
    pub btn_restore: gtk::Button,
    pub btn_delete: gtk::Button,
}

fn labeled_button(icon: &str, label: &str) -> gtk::Button {
    let b = gtk::Button::new();
    b.set_child(Some(
        &adw::ButtonContent::builder()
            .icon_name(icon)
            .label(label)
            .build(),
    ));
    b.add_css_class("flat");
    b
}

/// Botón solo con icono (acciones secundarias): la descripción sale al pasar
/// el ratón y la leen los lectores de pantalla.
fn icon_button(icon: &str, description: &str) -> gtk::Button {
    let b = gtk::Button::builder()
        .icon_name(icon)
        .tooltip_text(description)
        .css_classes(["flat"])
        .build();
    b.update_property(&[gtk::accessible::Property::Label(description)]);
    b
}

fn section_row(section: Section) -> gtk::ListBoxRow {
    let row = gtk::Box::builder()
        .spacing(12)
        .margin_top(10)
        .margin_bottom(10)
        .margin_start(6)
        .build();
    row.append(&gtk::Image::from_icon_name(section.icon()));
    row.append(&gtk::Label::new(Some(section.label())));
    gtk::ListBoxRow::builder().child(&row).build()
}

/// Menú «Nuevo» (como en la web): subir, carpeta nueva y subida protegida.
fn new_menu() -> gtk::gio::Menu {
    let menu = gtk::gio::Menu::new();
    let upload = gtk::gio::Menu::new();
    upload.append(Some("Subir archivos…"), Some("win.upload-files"));
    upload.append(Some("Subir carpeta…"), Some("win.upload-folders"));
    menu.append_section(None, &upload);
    let create = gtk::gio::Menu::new();
    create.append(Some("Carpeta nueva…"), Some("win.new-folder"));
    create.append(Some("Álbum nuevo…"), Some("win.new-album"));
    menu.append_section(None, &create);
    let protected = gtk::gio::Menu::new();
    protected.append(
        Some("Subir desde una ruta protegida…"),
        Some("win.upload-protected"),
    );
    menu.append_section(None, &protected);
    menu
}

fn main_menu() -> gtk::gio::Menu {
    let menu = gtk::gio::Menu::new();
    let main = gtk::gio::Menu::new();
    main.append(Some("Recargar"), Some("win.reload"));
    main.append(
        Some("Buscar actualización del motor"),
        Some("win.check-engine"),
    );
    menu.append_section(None, &main);
    let session = gtk::gio::Menu::new();
    session.append(Some("Cerrar sesión"), Some("win.sign-out"));
    menu.append_section(None, &session);
    let about = gtk::gio::Menu::new();
    about.append(Some("Preferencias"), Some("win.preferences"));
    about.append(Some("Acerca de Drive Deck"), Some("win.about"));
    menu.append_section(None, &about);
    menu
}

fn sort_header(label: &str, key: SortKey, width: Option<i32>, xalign: f32) -> SortHeader {
    let text = gtk::Label::builder()
        .label(label)
        .xalign(xalign)
        .hexpand(true)
        .build();
    let arrow = gtk::Image::builder()
        .icon_name("pan-down-symbolic")
        .visible(false)
        .build();
    let inner = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    inner.append(&text);
    inner.append(&arrow);
    let button = gtk::Button::builder()
        .child(&inner)
        .css_classes(["flat", "column-header"])
        .tooltip_text(format!("Ordenar por {}", label.to_lowercase()))
        .build();
    // `hexpand` explícito: si no, la etiqueta interior expande también las
    // columnas de ancho fijo y la cabecera no cuadra con las filas.
    match width {
        Some(w) => {
            button.set_width_request(w);
            button.set_hexpand(false);
        }
        None => button.set_hexpand(true),
    }
    SortHeader { key, button, arrow }
}

impl Layout {
    pub fn build(window: &adw::ApplicationWindow) -> Self {
        // --- Pantalla de estado --------------------------------------------
        let status_button = gtk::Button::builder()
            .halign(gtk::Align::Center)
            .css_classes(["pill", "suggested-action"])
            .build();
        let status_progress = gtk::ProgressBar::builder()
            .visible(false)
            .show_text(true)
            .width_request(320)
            .halign(gtk::Align::Center)
            .build();
        let status_link = gtk::LinkButton::builder()
            .label("Abrir de nuevo la página de inicio de sesión")
            .visible(false)
            .build();
        let status_box = gtk::Box::new(gtk::Orientation::Vertical, 18);
        status_box.append(&status_button);
        status_box.append(&status_progress);
        status_box.append(&status_link);
        let status = InfoPage::new("folder-remote-symbolic", "", Some(status_box.upcast_ref()));
        let status_view = adw::ToolbarView::new();
        status_view.add_top_bar(&adw::HeaderBar::builder().show_title(false).build());
        status_view.set_content(Some(status.widget()));

        // --- Barra lateral -------------------------------------------------
        let new_button = gtk::MenuButton::builder()
            .menu_model(&new_menu())
            .css_classes(["suggested-action", "pill", "new-button"])
            .margin_start(12)
            .margin_end(12)
            .margin_top(6)
            .margin_bottom(6)
            .build();
        new_button.set_child(Some(
            &adw::ButtonContent::builder()
                .icon_name("list-add-symbolic")
                .label("Nuevo")
                .build(),
        ));
        let sections = gtk::ListBox::builder()
            .css_classes(["navigation-sidebar"])
            .build();
        for s in Section::ALL {
            sections.append(&section_row(s));
        }
        let usage = gtk::Label::builder()
            .xalign(0.0)
            .wrap(true)
            .css_classes(["dim-label", "caption"])
            .margin_start(18)
            .margin_end(18)
            .margin_bottom(12)
            .margin_top(6)
            .build();
        let sidebar_box = gtk::Box::new(gtk::Orientation::Vertical, 0);
        sidebar_box.append(&new_button);
        sidebar_box.append(
            &gtk::ScrolledWindow::builder()
                .hscrollbar_policy(gtk::PolicyType::Never)
                .vexpand(true)
                .child(&sections)
                .build(),
        );
        sidebar_box.append(&usage);
        let sidebar_header = adw::HeaderBar::new();
        sidebar_header.pack_end(
            &gtk::MenuButton::builder()
                .icon_name("open-menu-symbolic")
                .menu_model(&main_menu())
                .tooltip_text("Menú principal")
                .primary(true)
                .build(),
        );
        let sidebar_view = adw::ToolbarView::new();
        sidebar_view.add_top_bar(&sidebar_header);
        sidebar_view.set_content(Some(&sidebar_box));
        let sidebar_page = adw::NavigationPage::builder()
            .title("Drive Deck")
            .child(&sidebar_view)
            .build();

        // --- Contenido -----------------------------------------------------
        let back = gtk::Button::builder()
            .icon_name("go-up-symbolic")
            .tooltip_text("Carpeta superior (Alt+↑)")
            .build();
        let title = adw::WindowTitle::new("Mis archivos", "");
        let search_toggle = gtk::ToggleButton::builder()
            .icon_name("system-search-symbolic")
            .tooltip_text("Buscar en esta carpeta (Ctrl+F)")
            .build();
        let busy = gtk::Spinner::builder().visible(false).build();
        let busy_label = gtk::Label::builder()
            .css_classes(["dim-label", "caption"])
            .visible(false)
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .max_width_chars(28)
            .build();
        let header = adw::HeaderBar::new();
        header.set_title_widget(Some(&title));
        header.pack_start(&back);
        header.pack_end(&search_toggle);
        header.pack_end(&busy);
        header.pack_end(&busy_label);

        let search_entry = gtk::SearchEntry::builder()
            .placeholder_text("Filtrar por nombre")
            .hexpand(true)
            .build();
        let search_bar = gtk::SearchBar::builder()
            .child(
                &adw::Clamp::builder()
                    .child(&search_entry)
                    .maximum_size(480)
                    .build(),
            )
            .build();
        search_bar.connect_entry(&search_entry);
        search_toggle
            .bind_property("active", &search_bar, "search-mode-enabled")
            .bidirectional()
            .build();

        let paste_banner = adw::Banner::builder().button_label("Mover aquí").build();
        let invite_banner = adw::Banner::builder().button_label("Ver").build();
        let trash_banner = adw::Banner::builder()
            .title("Lo que está en la papelera se puede restaurar o borrar para siempre")
            .button_label("Vaciar papelera")
            .build();

        // Cabecera de columnas (como la tabla de la web), ordenable con un clic.
        let sort_headers = vec![
            sort_header("Nombre", SortKey::Name, None, 0.0),
            sort_header("Modificado", SortKey::Modified, Some(DATE_WIDTH), 0.0),
            sort_header("Tamaño", SortKey::Size, Some(SIZE_WIDTH), 1.0),
        ];
        let columns = gtk::Box::builder()
            .css_classes(["column-headers"])
            .margin_start(50)
            .margin_end(12)
            .spacing(12)
            .build();
        for h in &sort_headers {
            columns.append(&h.button);
        }

        let list_scroller = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vexpand(true)
            .build();
        let empty = InfoPage::new("folder-symbolic", "Carpeta vacía", None);
        let loading = gtk::Spinner::builder()
            .spinning(true)
            .width_request(32)
            .height_request(32)
            .halign(gtk::Align::Center)
            .valign(gtk::Align::Center)
            .build();
        let content = gtk::Stack::builder()
            .transition_type(gtk::StackTransitionType::Crossfade)
            .vexpand(true)
            .build();
        content.add_named(&list_scroller, Some(page::LIST));
        content.add_named(empty.widget(), Some(page::EMPTY));
        content.add_named(&loading, Some(page::LOADING));

        let transfers = TransfersPanel::new();
        let overlay = gtk::Overlay::new();
        overlay.set_child(Some(&content));
        overlay.add_overlay(transfers.widget());

        let selection_label = gtk::Label::builder().css_classes(["dim-label"]).build();
        let btn_open = labeled_button("document-open-symbolic", "Abrir");
        let btn_preview = labeled_button("view-reveal-symbolic", "Vista previa");
        btn_preview.set_tooltip_text(Some("Vista previa (Espacio)"));
        let btn_download = labeled_button("folder-download-symbolic", "Descargar");
        let btn_link = labeled_button("emblem-shared-symbolic", "Compartir");
        btn_link.set_tooltip_text(Some("Enlace público y personas con acceso"));
        let btn_cut = icon_button("edit-cut-symbolic", "Mover a otra carpeta (Ctrl+X)");
        let btn_copy = icon_button("edit-copy-symbolic", "Copiar a otra carpeta (Ctrl+C)");
        let btn_album = icon_button("view-grid-symbolic", "Añadir a un álbum");
        let btn_rename = icon_button("document-edit-symbolic", "Renombrar (F2)");
        let btn_trash = labeled_button("user-trash-symbolic", "Papelera");
        let btn_restore = labeled_button("edit-undo-symbolic", "Restaurar");
        let btn_delete = labeled_button("edit-delete-symbolic", "Borrar para siempre");
        btn_delete.add_css_class("destructive-action");
        let action_bar = gtk::ActionBar::builder().revealed(false).build();
        action_bar.pack_start(&selection_label);
        for b in [
            &btn_delete,
            &btn_restore,
            &btn_trash,
            &btn_rename,
            &btn_cut,
            &btn_copy,
            &btn_album,
            &btn_link,
            &btn_download,
            &btn_open,
            &btn_preview,
        ] {
            action_bar.pack_end(b);
        }

        let body = gtk::Box::new(gtk::Orientation::Vertical, 0);
        body.append(&paste_banner);
        body.append(&invite_banner);
        body.append(&trash_banner);
        body.append(&columns);
        body.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
        body.append(&overlay);

        let content_view = adw::ToolbarView::new();
        content_view.add_top_bar(&header);
        content_view.add_top_bar(&search_bar);
        content_view.set_content(Some(&body));
        content_view.add_bottom_bar(&action_bar);
        let content_page = adw::NavigationPage::builder()
            .title("Mis archivos")
            .child(&content_view)
            .build();

        let split = adw::NavigationSplitView::builder()
            .sidebar(&sidebar_page)
            .content(&content_page)
            .min_sidebar_width(220.0)
            .build();

        // Ventana estrecha (móvil o mosaico): barra lateral como página aparte.
        let narrow = adw::Breakpoint::new(
            adw::BreakpointCondition::parse("max-width: 640sp").expect("condición válida"),
        );
        narrow.add_setter(&split, "collapsed", Some(&true.to_value()));
        window.add_breakpoint(narrow);

        // No homogénea: cada pantalla se mide por sí sola.
        let stack = gtk::Stack::builder()
            .transition_type(gtk::StackTransitionType::Crossfade)
            .hhomogeneous(false)
            .vhomogeneous(false)
            .build();
        stack.add_named(&status_view, Some(page::STATUS));
        stack.add_named(&split, Some(page::BROWSER));

        let toasts = adw::ToastOverlay::new();
        toasts.set_child(Some(&stack));

        Self {
            toasts,
            stack,
            status,
            status_button,
            status_progress,
            status_link,
            split,
            sections,
            usage,
            content_page,
            back,
            title,
            search_toggle,
            search_bar,
            search_entry,
            busy,
            busy_label,
            columns,
            sort_headers,
            content,
            list_scroller,
            empty,
            transfers,
            paste_banner,
            invite_banner,
            trash_banner,
            action_bar,
            selection_label,
            btn_open,
            btn_preview,
            btn_download,
            btn_link,
            btn_cut,
            btn_copy,
            btn_album,
            btn_rename,
            btn_trash,
            btn_restore,
            btn_delete,
        }
    }
}
