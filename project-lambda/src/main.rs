mod lsp;
use gtk4 as gtk;
use libadwaita as adw;
use sourceview5 as sv;
use std::fs;
use vte4 as vte;
use gtk4::glib;
use gtk4::gio;

use adw::prelude::*;
use gtk::prelude::*;
use gtk::{Application, Button, CellRendererText, FileChooserAction, FileChooserDialog, Label, Notebook, ResponseType, ScrolledWindow, TreeStore, TreeView, TreeViewColumn};
use adw::{ApplicationWindow, HeaderBar};
use sv::{prelude::*, Buffer, LanguageManager, View};
use vte::{prelude::*, Terminal, PtyFlags};
use glib::SpawnFlags;
use lsp::LspClient;

const APP_ID: &str = "com.github.jules.project-lambda";

fn main() {
    let rt = tokio::runtime::Runtime::new().expect("Failed to create Tokio runtime");

    let app = Application::builder().application_id(APP_ID).build();

    let rt_handle = rt.handle().clone();
    app.connect_activate(move |app| {
        build_ui(app, &rt_handle);
    });

    app.run();
}

fn populate_file_tree(tree_store: &TreeStore, path: &std::path::Path, parent: Option<&gtk::TreeIter>) {
    if let Ok(entries) = fs::read_dir(path) {
        for entry in entries.flatten() {
            let file_name = entry.file_name().to_string_lossy().to_string();

            if file_name.starts_with('.') || file_name == "target" {
                continue;
            }

            let file_path_str = entry.path().to_string_lossy().to_string();
            let new_iter = tree_store.insert_with_values(parent, None, &[(0, &file_name), (1, &file_path_str)]);

            if let Ok(file_type) = entry.file_type() {
                if file_type.is_dir() {
                    populate_file_tree(tree_store, &entry.path(), Some(&new_iter));
                }
            }
        }
    }
}

fn build_ui(app: &Application, rt: &tokio::runtime::Handle) {
    let window = ApplicationWindow::builder()
        .application(app)
        .default_width(1024)
        .default_height(768)
        .build();

    // Header Bar
    let header_bar = HeaderBar::builder()
        .title_widget(&adw::WindowTitle::new("Project Lambda", ""))
        .build();
    let open_button = Button::with_label("Open");
    let save_button = Button::with_label("Save");
    header_bar.pack_start(&open_button);
    header_bar.pack_end(&save_button);

    // File Tree View (Left Pane)
    let file_tree = TreeView::new();
    let tree_store = TreeStore::new(&[String::static_type(), String::static_type()]);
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

    let tree_store_clone = tree_store.clone();
    let window_clone = window.clone();
    open_button.connect_clicked(move |_| {
        let file_chooser = FileChooserDialog::new(
            Some("Open Folder"),
            Some(&window_clone),
            FileChooserAction::SelectFolder,
            &[("Open", ResponseType::Accept), ("Cancel", ResponseType::Cancel)],
        );

        let tree_store_clone_inner = tree_store_clone.clone();
        file_chooser.connect_response(move |dialog, response| {
            if response == ResponseType::Accept {
                if let Some(folder) = dialog.file() {
                    if let Some(path) = folder.path() {
                        tree_store_clone_inner.clear();
                        populate_file_tree(&tree_store_clone_inner, &path, None);
                    }
                }
            }
            dialog.destroy();
        });

        file_chooser.show();
    });

    // Editor (Right Pane)
    let notebook = Notebook::builder()
        .scrollable(true)
        .build();

    let lang_manager = LanguageManager::default();

    let lsp_client = LspClient::new(rt);

    let notebook_clone = notebook.clone();
    let lang_manager_clone = lang_manager.clone();
    let lsp_client_clone = lsp_client.clone();
    file_tree.connect_row_activated(move |tree_view, tree_path, _column| {
        let model = tree_view.model().unwrap();
        let iter = model.iter(tree_path).unwrap();
        let file_path_str = model.get::<String>(&iter, 1);
        let file_path = std::path::Path::new(&file_path_str);

        if file_path.is_file() {
            let content = fs::read_to_string(file_path).unwrap_or_default();
            let filename = file_path.file_name().unwrap().to_str().unwrap();

            let buffer = Buffer::new(None);
            if let Some(lang) = lang_manager_clone.language("python") {
                buffer.set_language(Some(&lang));
            }
            buffer.set_text(&content);

            let file_uri = format!("file://{}", file_path.to_string_lossy());
            let did_open_payload = serde_json::json!({
                "jsonrpc": "2.0",
                "method": "textDocument/didOpen",
                "params": {
                    "textDocument": {
                        "uri": file_uri,
                        "languageId": "python",
                        "version": 1,
                        "text": content
                    }
                }
            });
            lsp_client_clone.send_message(did_open_payload.to_string());

            let source_view = View::builder()
                .monospace(true)
                .editable(true)
                .cursor_visible(true)
                .buffer(&buffer)
                .build();

            let scrolled_editor = ScrolledWindow::builder()
                .child(&source_view)
                .build();

            let tab_label = Label::new(Some(filename));
            let page_num = notebook_clone.append_page(&scrolled_editor, Some(&tab_label));
            notebook_clone.set_current_page(Some(page_num));
        }
    });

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

    // Terminal
    let terminal = Terminal::builder()
        .font_scale(1.0)
        .build();

    let flags = PtyFlags::DEFAULT;
    let working_dir = std::env::current_dir().unwrap();

    terminal.spawn_async(
        flags,
        Some(working_dir.to_str().unwrap()),
        &["/bin/bash"],
        &[],
        SpawnFlags::DEFAULT,
        || {},
        -1,
        None::<&gio::Cancellable>,
        |_| {},
    );

    let scrolled_terminal = ScrolledWindow::builder()
        .child(&terminal)
        .build();

    // Right Pane
    let right_pane = gtk::Paned::builder()
        .orientation(gtk::Orientation::Vertical)
        .start_child(&notebook)
        .end_child(&scrolled_terminal)
        .position(450)
        .build();

    // Main Paned Layout
    let paned = gtk::Paned::builder()
        .orientation(gtk::Orientation::Horizontal)
        .start_child(&scrolled_tree)
        .end_child(&right_pane)
        .position(250)
        .build();

    // Main Content Box
    let main_vbox = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .build();
    main_vbox.append(&header_bar);
    main_vbox.append(&paned);

    window.set_content(Some(&main_vbox));
    window.show();
}