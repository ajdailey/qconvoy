//! A Received log row as a GObject, so cells bind to its properties.

use gtk4::glib;
use qconvoy_app::catalog;
use qconvoy_app::receive::ReceivedRow;

mod imp {
    use std::cell::{Cell, RefCell};

    use gtk4::glib;
    use gtk4::prelude::*;
    use gtk4::subclass::prelude::*;

    #[derive(Default, glib::Properties)]
    #[properties(wrapper_type = super::ReceivedObject)]
    pub struct ReceivedObject {
        #[property(get, set)]
        id: Cell<u64>,
        #[property(get, set)]
        time: RefCell<String>,
        #[property(get, set)]
        name: RefCell<String>,
        #[property(get, set)]
        size: RefCell<String>,
        #[property(get, set)]
        from: RefCell<String>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for ReceivedObject {
        const NAME: &'static str = "QConvoyReceivedRow";
        type Type = super::ReceivedObject;
    }

    #[glib::derived_properties]
    impl ObjectImpl for ReceivedObject {}
}

glib::wrapper! {
    /// One Received log row.
    pub struct ReceivedObject(ObjectSubclass<imp::ReceivedObject>);
}

impl ReceivedObject {
    /// A row showing `row`; its name is escaped by the controller.
    pub fn new(row: &ReceivedRow) -> ReceivedObject {
        glib::Object::builder()
            .property("id", row.id)
            .property("time", &row.time)
            .property("name", &row.name)
            .property("size", catalog::size_text(row.size))
            .property("from", &row.from)
            .build()
    }
}

impl Default for ReceivedObject {
    fn default() -> Self {
        glib::Object::new()
    }
}
