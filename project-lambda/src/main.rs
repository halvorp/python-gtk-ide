use gtk4 as gtk;
use libadwaita as adw;
use sourceview5 as sv;

use adw::prelude::*;
use gtk::{prelude::*, Application, TreeView, TreeStore, TreeViewColumn, CellRendererText, Notebook, ScrolledWindow, Label};
use adw::{ApplicationWindow, HeaderBar};
use sv::{prelude::*, View, LanguageManager, Buffer};

const APP_ID: &str = "com.github.jules.project-lambda";

fn main() {
    let app = Application::builder().application_id(APP_ID).build();
    app.connect_activate(build_ui);
    app.run();
}

fn build_ui(app: &Application) {
    // Header Bar
    let header_bar = HeaderBar::builder()
        .title_widget(&adw::WindowTitle::new("Project Lambda", ""))
        .build();
    let open_button = gtk::Button::with_label("Open");
    let save_button = gtk::Button::with_label("Save");
    header_bar.pack_start(&open_button);
    header_bar.pack_end(&save_button);

    // File Tree View (Left Pane)
    let file_tree = TreeView::new();
    let tree_store = TreeStore::new(&[String::static_type()]);
    file_tree.set_model(Some(&tree_store));

    let column = TreeViewColumn::new();
    let cell = CellRendererText::new();
    column.pack_start(&cell, true);
    column.add_attribute(&cell, "text", 0);
    column.set_title("Project Explorer");
    file_tree.append_column(&column);

    let scrolled_tree = ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .min_content_width(200)
        .child(&file_tree)
        .build();

    // Editor (Right Pane)
    let notebook = Notebook::builder()
        .scrollable(true)
        .build();

    let lang_manager = LanguageManager::default();
    let python_lang = lang_manager.language("python").unwrap();
    let buffer = Buffer::new(None);
    buffer.set_language(Some(&python_lang));
    buffer.set_text("print('Hello, Project Lambda!')");

    let source_view = View::builder()
        .monospace(true)
        .editable(true)
        .cursor_visible(true)
        .buffer(&buffer)
        .build();

    let scrolled_editor = ScrolledWindow::builder()
        .child(&source_view)
        .build();

    let tab_label = Label::new(Some("new_file.py"));
    notebook.append_page(&scrolled_editor, Some(&tab_label));

    // Paned Layout
    let paned = gtk::Paned::builder()
        .orientation(gtk::Orientation::Horizontal)
        .start_child(&scrolled_tree)
        .end_child(&notebook)
        .position(250)
        .build();

    // Main Content Box
    let main_vbox = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .build();
    main_vbox.append(&header_bar);
    main_vbox.append(&paned);

    // Main Window
    let window = ApplicationWindow::builder()
        .application(app)
        .default_width(1024)
        .default_height(768)
        .content(&main_vbox)
        .build();

    window.show();
}