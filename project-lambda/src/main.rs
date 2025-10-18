use gtk4 as gtk;
use libadwaita as adw;

use adw::prelude::*;
use gtk::{prelude::*, Application, TextView};
use adw::{ApplicationWindow, HeaderBar};

const APP_ID: &str = "com.github.jules.project-lambda";

fn main() {
    let app = Application::builder().application_id(APP_ID).build();

    app.connect_activate(build_ui);

    app.run();
}

fn build_ui(app: &Application) {
    let header_bar = HeaderBar::builder()
        .title_widget(&adw::WindowTitle::new("Project Lambda", ""))
        .build();

    let text_view = TextView::builder()
        .monospace(true)
        .editable(true)
        .cursor_visible(true)
        .build();

    let content = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .build();

    content.append(&header_bar);
    content.append(&text_view);

    let window = ApplicationWindow::builder()
        .application(app)
        .default_width(1024)
        .default_height(768)
        .content(&content)
        .build();

    window.show();
}