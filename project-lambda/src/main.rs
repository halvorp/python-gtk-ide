mod lsp;
mod lsp_types;
mod completion_provider;
use completion_provider::SimpleCompletionProvider;
use gtk4 as gtk;
use libadwaita as adw;
use sourceview5 as sv;
use std::fs;
use std::rc::Rc;
use std::cell::RefCell;
use std::collections::HashMap;
use vte4 as vte;
use gtk4::glib;
use gtk4::gio;

use adw::prelude::*;
use gtk::{Application, Button, CellRendererText, FileChooserAction, FileChooserDialog, Label, Notebook, ResponseType, ScrolledWindow, TreeStore, TreeView, TreeViewColumn, TextView};
use adw::{ApplicationWindow, HeaderBar};
use sv::{prelude::*, Buffer, LanguageManager, View};
use vte::{prelude::*, Terminal, PtyFlags};
use glib::subclass::prelude::*;
use sv::subclass::prelude::*;
use glib::SpawnFlags;
use lsp::LspClient;
use tokio::sync::mpsc;
use reqwest::Client;
use tokio::process::Command;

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
    let format_button = Button::with_label("Format");
    header_bar.pack_start(&open_button);
    header_bar.pack_start(&format_button);
    header_bar.pack_end(&save_button);
    let vibe_button = Button::with_label("Vibe");
    vibe_button.set_icon_name("system-search-symbolic"); // Just for fun
    header_bar.pack_end(&vibe_button);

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

    let (diag_tx, mut diag_rx) = mpsc::channel::<lsp_types::PublishDiagnosticsParams>(10);
    let (comp_tx, mut comp_rx) = mpsc::channel::<Vec<lsp_types::CompletionItem>>(10);
    let lsp_client = LspClient::new(rt, diag_tx, comp_tx);
    let completion_provider = SimpleCompletionProvider::new();

    let open_files = Rc::new(RefCell::new(
        HashMap::<sv::Buffer, std::path::PathBuf>::new()
    ));

    let notebook_clone = notebook.clone();
    let lang_manager_clone = lang_manager.clone();
    let lsp_client_clone = lsp_client.clone();
    let open_files_clone = open_files.clone(); // Clone for row_activated
    file_tree.connect_row_activated(move |tree_view, tree_path, _column| {
        if let Some(model) = tree_view.model() {
            if let Some(iter) = model.iter(tree_path) {
                let file_path_str = model.get::<String>(&iter, 1);
                let file_path = std::path::PathBuf::from(file_path_str);

                if file_path.is_file() {
                    let content = fs::read_to_string(&file_path).unwrap_or_default();
                    if let Some(filename) = file_path.file_name().and_then(|n| n.to_str()) {
                        let version = Rc::new(RefCell::new(1_u32));

                        let buffer = Buffer::new(None);
                        if let Some(lang) = lang_manager_clone.language("python") {
                            buffer.set_language(Some(&lang));
                        }
                        buffer.set_text(&content);

                        open_files_clone.borrow_mut().insert(buffer.clone(), file_path.clone());

                        let file_uri = format!("file://{}", file_path.to_string_lossy());
                        let did_open_payload = serde_json::json!({
                            "jsonrpc": "2.0",
                            "method": "textDocument/didOpen",
                            "params": {
                                "textDocument": {
                                    "uri": file_uri.clone(),
                                    "languageId": "python",
                                    "version": *version.borrow(),
                                    "text": content
                                }
                            }
                        });
                        lsp_client_clone.send_message(did_open_payload.to_string());

                        let lsp_client_clone_2 = lsp_client_clone.clone();
                        let file_uri_clone = file_uri.clone();
                        let version_clone = version.clone();

                        buffer.connect_changed(move |buf| {
                            *version_clone.borrow_mut() += 1;

                            let (start, end) = buf.bounds();
                            let text = buf.text(&start, &end, false);

                            let did_change_payload = serde_json::json!({
                                "jsonrpc": "2.0",
                                "method": "textDocument/didChange",
                                "params": {
                                    "textDocument": {
                                        "uri": file_uri_clone.clone(),
                                        "version": *version_clone.borrow()
                                    },
                                    "contentChanges": [
                                        { "text": &*text }
                                    ]
                                }
                            });
                            lsp_client_clone_2.send_message(did_change_payload.to_string());

                            let cursor_mark = buf.get_insert();
                            let cursor_iter = buf.iter_at_mark(&cursor_mark);
                            let completion_payload = serde_json::json!({
                                "jsonrpc": "2.0",
                                "id": 2,
                                "method": "textDocument/completion",
                                "params": {
                                    "textDocument": { "uri": file_uri_clone.clone() },
                                    "position": {
                                        "line": cursor_iter.line(),
                                        "character": cursor_iter.line_offset()
                                    }
                                }
                            });
                            lsp_client_clone_2.send_message(completion_payload.to_string());
                        });

                        let source_view = View::builder()
                            .monospace(true)
                            .editable(true)
                            .cursor_visible(true)
                            .buffer(&buffer)
                            .build();

                        let open_files_clone_2 = open_files_clone.clone();
                        let buffer_clone_for_destroy = buffer.clone();
                        source_view.connect_destroy(move |_| {
                            open_files_clone_2.borrow_mut().remove(&buffer_clone_for_destroy);
                        });

                        let scrolled_editor = ScrolledWindow::builder()
                            .child(&source_view)
                            .build();

                        let tab_label = Label::new(Some(filename));
                        let page_num = notebook_clone.append_page(&scrolled_editor, Some(&tab_label));
                        notebook_clone.set_current_page(Some(page_num));

                        let completion = source_view.completion();
                        completion.add_provider(&completion_provider);
                    }
                }
            }
        }
    });

    let completion_provider_clone = completion_provider.clone();
    let notebook_clone_for_completion = notebook.clone();
    glib::MainContext::default().spawn_local(async move {
        while let Some(items) = comp_rx.recv().await {
            completion_provider_clone.set_proposals(&items);
            if let Some(page_num) = notebook_clone_for_completion.current_page() {
                if let Some(scrolled_win) = notebook_clone_for_completion.nth_page(Some(page_num)) {
                    if let Some(source_view) = scrolled_win.child().and_then(|w| w.downcast::<sv::View>()) {
                        source_view.completion().show();
                    }
                }
            }
        }
    });

    let rt_clone_format = rt.clone();
    let notebook_clone_format = notebook.clone();
    let open_files_clone_format = open_files.clone();
    format_button.connect_clicked(move |_| {
        if let Some(page_num) = notebook_clone_format.current_page() {
            if let Some(scrolled_win) = notebook_clone_format.nth_page(Some(page_num)).and_then(|w| w.downcast::<ScrolledWindow>().ok()) {
                if let Some(source_view) = scrolled_win.child().and_then(|w| w.downcast::<sv::View>().ok()) {
                    let buffer = source_view.buffer();
                    if let Ok(sv_buffer) = buffer.downcast::<sv::Buffer>() {
                        if let Some(file_path) = open_files_clone_format.borrow().get(&sv_buffer) {
                            let (tx, mut rx) = mpsc::channel(1);
                            let path_clone = file_path.clone();
                            let rt_clone = rt_clone_format.clone();

                            rt_clone.spawn(async move {
                                let _ = Command::new("isort").arg(&path_clone).status().await;
                                let _ = Command::new("black").arg(&path_clone).status().await;
                                let result = tokio::fs::read_to_string(&path_clone).await;
                                tx.send(result).await.expect("Failed to send format result");
                            });

                            let buffer_clone = sv_buffer.clone();
                            glib::MainContext::default().spawn_local(async move {
                                if let Some(result) = rx.recv().await {
                                    if let Ok(formatted_text) = result {
                                        buffer_clone.set_text(&formatted_text);
                                    }
                                }
                            });
                        }
                    }
                }
            }
        }
    });

    if let Some(python_lang) = lang_manager.language("python") {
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
    }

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

    // Problems Tab
    let problems_view = TextView::builder()
        .editable(false)
        .cursor_visible(false)
        .monospace(true)
        .build();

    let problems_buffer = problems_view.buffer();
    let problems_buffer_clone = problems_buffer.clone();

    glib::MainContext::default().spawn_local(async move {
        while let Some(params) = diag_rx.recv().await {
            problems_buffer_clone.set_text("");
            for diag in params.diagnostics {
                let msg = format!(
                    "L{}:{} - {}\n",
                    diag.range.start.line + 1,
                    diag.range.start.character + 1,
                    diag.message
                );
                problems_buffer_clone.insert_at_cursor(&msg);
            }
        }
    });

    let scrolled_problems = ScrolledWindow::builder()
        .child(&problems_view)
        .build();

    // Bottom Notebook for Terminal/Problems
    let bottom_notebook = Notebook::builder()
        .scrollable(true)
        .build();

    let terminal_label = Label::new(Some("Terminal"));
    bottom_notebook.append_page(&scrolled_terminal, Some(&terminal_label));

    let problems_label = Label::new(Some("Problems"));
    bottom_notebook.append_page(&scrolled_problems, Some(&problems_label));

    // Right Pane
    let right_pane = gtk::Paned::builder()
        .orientation(gtk::Orientation::Vertical)
        .start_child(&notebook)
        .end_child(&bottom_notebook)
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

    let rt_clone_vibe = rt.clone();
    let notebook_clone_vibe = notebook.clone();
    let problems_buffer_clone_vibe = problems_buffer.clone();
    let bottom_notebook_clone_vibe = bottom_notebook.clone();
    vibe_button.connect_clicked(move |_| {
        let api_key = "YOUR_GEMINI_API_KEY"; // TODO: Load from rusqlite

        // 1. Get current code
        let code = if let Some(page_num) = notebook_clone_vibe.current_page() {
            if let Some(scrolled_win) = notebook_clone_vibe.nth_page(Some(page_num)).and_then(|w| w.downcast::<ScrolledWindow>().ok()) {
                if let Some(source_view) = scrolled_win.child().and_then(|w| w.downcast::<sv::View>().ok()) {
                    let buffer = source_view.buffer();
                    if let Ok(sv_buffer) = buffer.downcast::<sv::Buffer>() {
                        let (start, end) = sv_buffer.bounds();
                        sv_buffer.text(&start, &end, false).to_string()
                    } else { return; }
                } else { return; }
            } else { return; }
        } else { return; };

        // 2. Get current problems
        let (start, end) = problems_buffer_clone_vibe.bounds();
        let problems = problems_buffer_clone_vibe.text(&start, &end, false).to_string();

        let (tx, mut rx) = mpsc::channel(1);
        let rt_clone = rt_clone_vibe.clone();

        rt_clone.spawn(async move {
            let prompt = format!(
                "You are an expert Python developer. Here is my code:\n\n```python\n{}\n```\n\nHere are the problems my IDE is reporting:\n\n{}\n\nPlease provide a fix or explanation.",
                code, problems
            );

            let http_client = Client::new();
            let gemini_url = format!("https://generativelanguage.googleapis.com/v1beta/models/gemini-pro:generateContent?key={}", api_key);

            let payload = serde_json::json!({
                "contents": [{ "parts": [{ "text": prompt }] }]
            });

            let res = http_client.post(&gemini_url)
                .json(&payload)
                .send()
                .await;

            let result_text = match res {
                Ok(response) => {
                    if let Ok(json) = response.json::<serde_json::Value>().await {
                        json["candidates"][0]["content"]["parts"][0]["text"].as_str().unwrap_or("Error: Could not parse Gemini response.").to_string()
                    } else { "Error: Failed to parse JSON response.".to_string() }
                },
                Err(e) => format!("Error: Failed to call API: {}", e)
            };
            tx.send(result_text).await.expect("Failed to send Vibe result");
        });

        let bottom_notebook_clone_inner = bottom_notebook_clone_vibe.clone();
        glib::MainContext::default().spawn_local(async move {
            if let Some(result_text) = rx.recv().await {
                let result_view = TextView::builder()
                    .editable(false)
                    .wrap_mode(gtk::WrapMode::Word)
                    .monospace(true)
                    .build();
                result_view.buffer().set_text(&result_text);

                let scrolled_result = ScrolledWindow::builder()
                    .child(&result_view)
                    .build();

                let result_label = Label::new(Some("Vibe Result"));
                let page_num = bottom_notebook_clone_inner.append_page(&scrolled_result, Some(&result_label));
                bottom_notebook_clone_inner.set_current_page(Some(page_num));
            }
        });
    });

    window.set_content(Some(&main_vbox));
    window.show();
}