//! Construcción de la ventana: solo estructura, sin lógica. La ventana
//! (`window.rs`) conecta las señales y decide qué se muestra.

use deck_core::Section;
use relm4::adw::{self, prelude::*};
use relm4::gtk;

use super::info_page::InfoPage;

/// Páginas de la pila principal.
pub mod page {
    pub const STATUS: &str = "status";
    pub const BROWSER: &str = "browser";
    pub const LIST: &str = "list";
    pub const EMPTY: &str = "empty";
    pub const LOADING: &str = "loading";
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
    // Explorador
    pub split: adw::NavigationSplitView,
    pub sections: gtk::ListBox,
    pub content_page: adw::NavigationPage,
    pub back: gtk::Button,
    pub title: adw::WindowTitle,
    pub search_toggle: gtk::ToggleButton,
    pub search_bar: gtk::SearchBar,
    pub search_entry: gtk::SearchEntry,
    pub new_folder: gtk::Button,
    pub upload: gtk::MenuButton,
    pub busy: gtk::Spinner,
    pub busy_label: gtk::Label,
    pub sort: gtk::DropDown,
    pub content: gtk::Stack,
    pub list_scroller: gtk::ScrolledWindow,
    pub empty: InfoPage,
    pub paste_banner: adw::Banner,
    pub trash_banner: adw::Banner,
    pub action_bar: gtk::ActionBar,
    pub selection_label: gtk::Label,
    pub btn_open: gtk::Button,
    pub btn_download: gtk::Button,
    pub btn_link: gtk::Button,
    pub btn_cut: gtk::Button,
    pub btn_rename: gtk::Button,
    pub btn_trash: gtk::Button,
    pub btn_restore: gtk::Button,
    pub btn_delete: gtk::Button,
}

fn icon_button(icon: &str, tooltip: &str) -> gtk::Button {
    gtk::Button::builder()
        .icon_name(icon)
        .tooltip_text(tooltip)
        .build()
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
        let sections = gtk::ListBox::builder()
            .css_classes(["navigation-sidebar"])
            .build();
        for s in Section::ALL {
            sections.append(&section_row(s));
        }
        let sidebar_header = adw::HeaderBar::new();
        let menu = gio_menu();
        sidebar_header.pack_end(
            &gtk::MenuButton::builder()
                .icon_name("open-menu-symbolic")
                .menu_model(&menu)
                .tooltip_text("Menú principal")
                .primary(true)
                .build(),
        );
        let sidebar_view = adw::ToolbarView::new();
        sidebar_view.add_top_bar(&sidebar_header);
        sidebar_view.set_content(Some(
            &gtk::ScrolledWindow::builder()
                .hscrollbar_policy(gtk::PolicyType::Never)
                .child(&sections)
                .build(),
        ));
        let sidebar_page = adw::NavigationPage::builder()
            .title("Drive Deck")
            .child(&sidebar_view)
            .build();

        // --- Contenido -----------------------------------------------------
        let back = icon_button("go-up-symbolic", "Carpeta superior (Alt+↑)");
        let title = adw::WindowTitle::new("Mis archivos", "");
        let search_toggle = gtk::ToggleButton::builder()
            .icon_name("system-search-symbolic")
            .tooltip_text("Buscar en esta carpeta (Ctrl+F)")
            .build();
        let new_folder = icon_button("folder-new-symbolic", "Nueva carpeta (Ctrl+Shift+N)");
        let upload_menu = gtk::gio::Menu::new();
        upload_menu.append(Some("Subir archivos…"), Some("win.upload-files"));
        upload_menu.append(Some("Subir carpetas…"), Some("win.upload-folders"));
        let upload = gtk::MenuButton::builder()
            .icon_name("document-send-symbolic")
            .tooltip_text("Subir (o arrastra archivos a la ventana)")
            .menu_model(&upload_menu)
            .build();
        let busy = gtk::Spinner::builder().visible(false).build();
        let busy_label = gtk::Label::builder()
            .css_classes(["dim-label", "caption"])
            .visible(false)
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .max_width_chars(28)
            .build();
        let sort = gtk::DropDown::from_strings(&["Nombre", "Tamaño", "Fecha"]);
        sort.set_tooltip_text(Some("Ordenar por"));

        let header = adw::HeaderBar::new();
        header.set_title_widget(Some(&title));
        header.pack_start(&back);
        header.pack_end(&upload);
        header.pack_end(&new_folder);
        header.pack_end(&search_toggle);
        header.pack_end(&sort);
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

        let paste_banner = adw::Banner::builder().button_label("Pegar aquí").build();
        let trash_banner = adw::Banner::builder()
            .title("Lo que está en la papelera se puede restaurar o borrar para siempre")
            .button_label("Vaciar papelera")
            .build();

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
            .build();
        content.add_named(&list_scroller, Some(page::LIST));
        content.add_named(empty.widget(), Some(page::EMPTY));
        content.add_named(&loading, Some(page::LOADING));

        let selection_label = gtk::Label::builder().css_classes(["dim-label"]).build();
        let btn_open = labeled_button("document-open-symbolic", "Abrir");
        let btn_download = labeled_button("folder-download-symbolic", "Descargar");
        let btn_link = labeled_button("insert-link-symbolic", "Enlace");
        let btn_cut = labeled_button("edit-cut-symbolic", "Mover");
        let btn_rename = labeled_button("document-edit-symbolic", "Renombrar");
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
            &btn_link,
            &btn_download,
            &btn_open,
        ] {
            action_bar.pack_end(b);
        }

        let body = gtk::Box::new(gtk::Orientation::Vertical, 0);
        body.append(&paste_banner);
        body.append(&trash_banner);
        body.append(&content);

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
            .min_sidebar_width(200.0)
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
            content_page,
            back,
            title,
            search_toggle,
            search_bar,
            search_entry,
            new_folder,
            upload,
            busy,
            busy_label,
            sort,
            content,
            list_scroller,
            empty,
            paste_banner,
            trash_banner,
            action_bar,
            selection_label,
            btn_open,
            btn_download,
            btn_link,
            btn_cut,
            btn_rename,
            btn_trash,
            btn_restore,
            btn_delete,
        }
    }
}

fn gio_menu() -> gtk::gio::Menu {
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
    about.append(Some("Acerca de Drive Deck"), Some("win.about"));
    menu.append_section(None, &about);
    menu
}
