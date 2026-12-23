//! A Send table row as a GObject, so a cell bound to a property updates
//! when the controller changes that row and the selection is kept.

use gtk4::glib;
use gtk4::subclass::prelude::*;
use qconvoy_app::catalog;
use qconvoy_app::send::RowView;

mod imp {
    use std::cell::{Cell, RefCell};

    use gtk4::glib;
    use gtk4::prelude::*;
    use gtk4::subclass::prelude::*;

    #[derive(Default, glib::Properties)]
    #[properties(wrapper_type = super::RowObject)]
    pub struct RowObject {
        #[property(get, set)]
        pub(super) name: RefCell<String>,
        #[property(get, set)]
        pub(super) size: RefCell<String>,
        #[property(get, set)]
        pub(super) status: RefCell<String>,
        #[property(get, set)]
        pub(super) fraction: Cell<f64>,
        #[property(get, set)]
        pub(super) sending: Cell<bool>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for RowObject {
        const NAME: &'static str = "QConvoySendRow";
        type Type = super::RowObject;
    }

    #[glib::derived_properties]
    impl ObjectImpl for RowObject {}
}

glib::wrapper! {
    /// One Send table row.
    pub struct RowObject(ObjectSubclass<imp::RowObject>);
}

impl RowObject {
    /// A row showing `row`, its fields set directly: nothing observes a new
    /// object, and the property setters took ten times as long.
    pub fn new(row: &RowView) -> RowObject {
        let o: RowObject = glib::Object::new();
        let imp = o.imp();
        let (fraction, sending) = progress(row);
        imp.name.replace(row.name.clone());
        imp.size.replace(catalog::size_text(row.size));
        imp.status.replace(row.status.clone());
        imp.fraction.set(fraction);
        imp.sending.set(sending);
        o
    }

    /// Shows `row`; a property set to its current value notifies nothing.
    pub fn show(&self, row: &RowView) {
        let size = catalog::size_text(row.size);
        let (fraction, sending) = progress(row);
        let set_text = |current: String, new: &str, set: &dyn Fn(&str)| {
            if current != new {
                set(new);
            }
        };
        set_text(self.name(), &row.name, &|v| self.set_name(v));
        set_text(self.size(), &size, &|v| self.set_size(v));
        set_text(self.status(), &row.status, &|v| self.set_status(v));
        if (self.fraction() - fraction).abs() > f64::EPSILON {
            self.set_fraction(fraction);
        }
        if self.sending() != sending {
            self.set_sending(sending);
        }
    }
}

/// The progress bar's fraction and visibility for `row`.
fn progress(row: &RowView) -> (f64, bool) {
    match row.progress {
        Some((done, total)) if total > 0 => (done as f64 / total as f64, true),
        Some(_) => (0.0, true),
        None => (0.0, false),
    }
}

impl Default for RowObject {
    fn default() -> Self {
        glib::Object::new()
    }
}
