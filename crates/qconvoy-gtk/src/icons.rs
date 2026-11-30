//! Icons: the `assets/icons/ui/` SVGs on buttons, inked for the theme, and
//! the program icon for windows and About.
//!
//! The SVGs are compiled in. Each draws in `currentColor`, which is replaced
//! by the theme's ink and drawn at twice its 16 px size, so it stays sharp at
//! a scale factor of 2. [`Icons::reink`] redraws every registered image after
//! a theme switch. GTK 4 popover menus show no icon beside a labeled item, so
//! menu items carry none.
//!
//! The window icon is a theme icon name: [`register_app_icons`] adds the
//! program SVGs, compiled into a GResource by `build.rs`, to the display's
//! icon theme.

use std::cell::RefCell;

use gtk4::prelude::*;
use gtk4::{gdk, gio, glib};

/// One UI icon.
#[allow(missing_docs, reason = "each variant is its SVG")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Add,
    Clear,
    Copy,
    Open,
    Paste,
    Reload,
    Remove,
    Reveal,
    Save,
    Send,
    Stop,
}

fn svg(icon: Icon) -> &'static str {
    match icon {
        Icon::Add => include_str!("../../../assets/icons/ui/add.svg"),
        Icon::Clear => include_str!("../../../assets/icons/ui/clear.svg"),
        Icon::Copy => include_str!("../../../assets/icons/ui/copy.svg"),
        Icon::Open => include_str!("../../../assets/icons/ui/open.svg"),
        Icon::Paste => include_str!("../../../assets/icons/ui/paste.svg"),
        Icon::Reload => include_str!("../../../assets/icons/ui/reload.svg"),
        Icon::Remove => include_str!("../../../assets/icons/ui/remove.svg"),
        Icon::Reveal => include_str!("../../../assets/icons/ui/reveal.svg"),
        Icon::Save => include_str!("../../../assets/icons/ui/save.svg"),
        Icon::Send => include_str!("../../../assets/icons/ui/send.svg"),
        Icon::Stop => include_str!("../../../assets/icons/ui/stop.svg"),
    }
}

/// The ink of icons on a light or a dark theme.
pub fn ink(dark: bool) -> &'static str {
    if dark { "#e6e6e6" } else { "#303030" }
}

/// The SVG text of `icon` inked for the theme, at 32 px.
pub fn inked(icon: Icon, dark: bool) -> String {
    svg(icon)
        .replace("currentColor", ink(dark))
        .replace("width=\"16\" height=\"16\"", "width=\"32\" height=\"32\"")
}

fn texture(text: String) -> Option<gdk::Texture> {
    gdk::Texture::from_bytes(&glib::Bytes::from_owned(text.into_bytes())).ok()
}

/// The images showing UI icons, redrawn on a theme switch.
#[derive(Default)]
pub struct Icons {
    images: RefCell<Vec<(glib::WeakRef<gtk4::Image>, Icon)>>,
    dark: std::cell::Cell<bool>,
}

impl Icons {
    /// A 16 px image of `icon` in the current ink.
    pub fn image(&self, icon: Icon) -> gtk4::Image {
        let image = gtk4::Image::new();
        image.set_pixel_size(16);
        image.set_paintable(texture(inked(icon, self.dark.get())).as_ref());
        self.images.borrow_mut().push((image.downgrade(), icon));
        image
    }

    /// Redraws every live image in the ink of `dark`.
    pub fn reink(&self, dark: bool) {
        self.dark.set(dark);
        self.images
            .borrow_mut()
            .retain(|(weak, icon)| match weak.upgrade() {
                Some(image) => {
                    image.set_paintable(texture(inked(*icon, dark)).as_ref());
                    true
                }
                None => false,
            });
    }

    /// True when the images are inked for a dark theme.
    pub fn dark(&self) -> bool {
        self.dark.get()
    }
}

/// A button showing `icon` and `label`.
pub fn button(icons: &Icons, icon: Option<Icon>, label: &str) -> gtk4::Button {
    let content = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
    if let Some(icon) = icon {
        content.append(&icons.image(icon));
    }
    content.append(&gtk4::Label::new(Some(label)));
    let b = gtk4::Button::new();
    b.set_child(Some(&content));
    b
}

/// A square button showing only `icon`, named `name` for a screen reader.
pub fn icon_button(icons: &Icons, icon: Icon, name: &str) -> gtk4::Button {
    let b = gtk4::Button::new();
    b.set_child(Some(&icons.image(icon)));
    b.add_css_class("qconvoy-square");
    b.update_property(&[gtk4::accessible::Property::Label(name)]);
    b.connect_map(crate::widgets::square_later);
    crate::widgets::style();
    b
}

const RESOURCES: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/qconvoy-gtk.gresource"));
/// The resource path holding the program icons.
pub const RESOURCE_PATH: &str = "/io/github/ajdailey/qconvoy/icons";

/// Registers the program icons with the default display's icon theme.
pub fn register_app_icons() {
    if let Ok(resource) = gio::Resource::from_data(&glib::Bytes::from_static(RESOURCES)) {
        gio::resources_register(&resource);
    }
    if let Some(display) = gdk::Display::default() {
        gtk4::IconTheme::for_display(&display).add_resource_path(RESOURCE_PATH);
    }
}

/// The program icon for About, 48 px, in the variant of the theme.
pub fn app_image(name: &str, dark: bool) -> gtk4::Image {
    let suffix = if dark { "" } else { "-light" };
    let path = format!("{RESOURCE_PATH}/scalable/apps/{name}{suffix}.svg");
    let image = gtk4::Image::from_resource(&path);
    image.set_pixel_size(48);
    image
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_inks_and_doubles() {
        for icon in [
            Icon::Add,
            Icon::Clear,
            Icon::Copy,
            Icon::Open,
            Icon::Paste,
            Icon::Reload,
            Icon::Remove,
            Icon::Reveal,
            Icon::Save,
            Icon::Send,
            Icon::Stop,
        ] {
            for dark in [false, true] {
                let text = inked(icon, dark);
                assert!(!text.contains("currentColor"), "{icon:?}");
                assert!(
                    text.contains(ink(dark)) && text.contains("width=\"32\""),
                    "{icon:?}"
                );
            }
        }
    }
}
