use gtk4 as gtk;
use sourceview5 as sv;
use std::cell::RefCell;
use libadwaita as adw;

use adw::prelude::*;
use gtk::glib;
use sv::prelude::*;
use gtk4::gio;
use gtk4::subclass::prelude::ObjectSubclassIsExt;

use crate::lsp_types; // Assuming lsp_types.rs is at crate root

mod imp {
    use super::*;
    use glib::subclass::prelude::*;
    use sv::subclass::prelude::*;

    // This is our internal state.
    // We hold a Vec of the *concrete* CompletionItem objects.
    #[derive(Default)]
    pub struct SimpleCompletionProvider {
        pub proposals: RefCell<Vec<sv::CompletionItem>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for SimpleCompletionProvider {
        const NAME: &'static str = "SimpleCompletionProvider";
        type Type = super::SimpleCompletionProvider;
        type ParentType = glib::Object;
        type Interfaces = (sv::CompletionProvider,);
    }

    impl ObjectImpl for SimpleCompletionProvider {}

    // This is where we implement the sv::CompletionProvider interface
    impl CompletionProviderImpl for SimpleCompletionProvider {
        fn name(&self) -> &str {
            "lsp"
        }

        fn proposals(&self, _context: &sv::CompletionContext) -> Option<gio::ListModel> {
            let store = gio::ListStore::new(sv::CompletionItem::static_type());
            self.proposals.borrow().iter().for_each(|p| store.append(p));
            Some(store.upcast())
        }
    }
}

// This is the public, "wrapper" object
glib::wrapper! {
    pub struct SimpleCompletionProvider(ObjectSubclass<imp::SimpleCompletionProvider>)
        @implements sv::CompletionProvider;
}

impl SimpleCompletionProvider {
    /// Public constructor
    pub fn new() -> Self {
        glib::Object::new()
    }

    /// This is our custom Rust method to update the internal list.
    /// This is where we fix Error 1!
    pub fn set_proposals(&self, items: &[lsp_types::CompletionItem]) {
        let proposals = items
            .iter()
            .map(|item| {
                // --- THIS IS THE FIX FOR ERROR 1 ---
                // Create a concrete `CompletionItem`, not a `CompletionProposal`
                sv::CompletionItem::new_with_label(&item.label)
            })
            .collect();

        // Just update our internal list
        self.imp().proposals.replace(proposals);
    }
}