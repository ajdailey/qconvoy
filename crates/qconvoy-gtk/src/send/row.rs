//! A Send table row as a GObject, so a cell bound to a property updates
//! when the controller changes that row and the selection is kept.

use gtk4::glib;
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
        name: RefCell<String>,
        #[property(get, set)]
        size: RefCell<String>,
        #[property(get, set)]
        status: RefCell<String>,
        #[property(get, set)]
        fraction: Cell<f64>,
        #[property(get, set)]
        sending: Cell<bool>,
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
    /// A row showing `row`, its properties set at construction.
    pub fn new(row: &RowView) -> RowObject {
        let (fraction, sending) = progress(row);
        glib::Object::builder()
            .property("name", &row.name)
            .property("size", catalog::size_text(row.size))
            .property("status", &row.status)
            .property("fraction", fraction)
            .property("sending", sending)
            .build()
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
