//! A multiple selection kept as one bitset over a list model, without
//! `gtk4::MultiSelection`'s hash entry per selected item: selecting,
//! clearing and swapping the model cost only the bitset ranges they touch.
//! A row removed and inserted again comes back unselected.

use gtk4::prelude::*;
use gtk4::subclass::prelude::*;
use gtk4::{gio, glib};

mod imp {
    use std::cell::RefCell;

    use super::*;

    pub struct RowSelection {
        pub model: RefCell<Option<gio::ListModel>>,
        pub changed: RefCell<Option<glib::SignalHandlerId>>,
        pub selected: RefCell<gtk4::Bitset>,
    }

    impl Default for RowSelection {
        fn default() -> Self {
            RowSelection {
                model: RefCell::default(),
                changed: RefCell::default(),
                selected: RefCell::new(gtk4::Bitset::new_empty()),
            }
        }
    }

    #[glib::object_subclass]
    impl ObjectSubclass for RowSelection {
        const NAME: &'static str = "QConvoyRowSelection";
        type Type = super::RowSelection;
        type Interfaces = (gio::ListModel, gtk4::SelectionModel);
    }

    impl ObjectImpl for RowSelection {
        fn dispose(&self) {
            self.obj().detach();
        }
    }

    impl ListModelImpl for RowSelection {
        fn item_type(&self) -> glib::Type {
            glib::Object::static_type()
        }

        fn n_items(&self) -> u32 {
            self.model.borrow().as_ref().map_or(0, |m| m.n_items())
        }

        fn item(&self, position: u32) -> Option<glib::Object> {
            self.model.borrow().as_ref()?.item(position)
        }
    }

    impl SelectionModelImpl for RowSelection {
        fn is_selected(&self, position: u32) -> bool {
            self.selected.borrow().contains(position)
        }

        fn selection_in_range(&self, _position: u32, _n_items: u32) -> gtk4::Bitset {
            self.selected.borrow().copy()
        }

        fn set_selection(&self, selected: &gtk4::Bitset, mask: &gtk4::Bitset) -> bool {
            let old = self.selected.borrow().copy();
            let new = old.copy();
            new.subtract(mask);
            let set = selected.copy();
            set.intersect(mask);
            new.union(&set);
            // Positions past the last row stay unselected.
            let n = self.n_items();
            new.remove_range(n, u32::MAX.saturating_sub(n));
            // Symmetric difference: the positions that changed.
            let changed = old.copy();
            changed.difference(&new);
            self.selected.replace(new);
            if !changed.is_empty() {
                let (first, last) = (changed.minimum(), changed.maximum());
                self.obj()
                    .selection_changed(first, last.saturating_sub(first).saturating_add(1));
            }
            true
        }
    }
}

glib::wrapper! {
    /// A multiple selection over a list model, kept as one bitset.
    pub struct RowSelection(ObjectSubclass<imp::RowSelection>)
        @implements gio::ListModel, gtk4::SelectionModel;
}

impl RowSelection {
    /// A selection over `model` with nothing selected.
    pub fn new(model: &impl IsA<gio::ListModel>) -> RowSelection {
        let s: RowSelection = glib::Object::new();
        s.set_model(model);
        s
    }

    /// Shows `model` with nothing selected: one items-changed over every
    /// row, whatever the old model held.
    pub fn set_model(&self, model: &impl IsA<gio::ListModel>) {
        let before = self.n_items();
        self.detach();
        let model = model.upcast_ref::<gio::ListModel>().clone();
        let weak = self.downgrade();
        let id = model.connect_items_changed(move |_, at, removed, added| {
            if let Some(s) = weak.upgrade() {
                s.imp().selected.borrow().splice(at, removed, added);
                s.items_changed(at, removed, added);
            }
        });
        let after = model.n_items();
        let imp = self.imp();
        imp.model.replace(Some(model));
        imp.changed.replace(Some(id));
        imp.selected.replace(gtk4::Bitset::new_empty());
        if before > 0 || after > 0 {
            self.items_changed(0, before, after);
        }
    }

    fn detach(&self) {
        let imp = self.imp();
        let model = imp.model.take();
        if let (Some(model), Some(id)) = (model, imp.changed.take()) {
            model.disconnect(id);
        }
    }
}
