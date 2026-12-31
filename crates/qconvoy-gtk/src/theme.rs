//! View > Theme and the zoom.
//!
//! Light and Dark set GTK's `gtk-application-prefer-dark-theme`. System
//! follows the desktop's `org.freedesktop.appearance color-scheme` through
//! the settings portal: read once at start, then on every `SettingChanged`,
//! so an OS switch while running applies at once. Every portal call is
//! asynchronous. When the portal refuses, GNOME's own `color-scheme` setting
//! is read and followed instead; without either, System is light. GTK 4.12
//! itself reads no color scheme.
//!
//! The zoom is a CSS font size on the program's windows, and [`Ink`] colors
//! their error texts, links, dim labels and column headers: GTK's own read under
//! 4.5:1 in one theme or both.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::sync::{Arc, Mutex, PoisonError};

use gtk4::prelude::*;
use gtk4::{gdk, gio, glib};
use qconvoy_app::ink::Ink;
use qconvoy_app::prefs::Theme;

use crate::wake::Waker;

/// Receives the resolved darkness after each theme change.
type OnChange = Box<dyn Fn(bool)>;

/// The applied theme and the desktop's preference.
pub struct ThemeFollow {
    theme: Cell<Theme>,
    desktop_dark: Cell<Option<bool>>,
    on_change: RefCell<Option<OnChange>>,
    proxy: RefCell<Option<gio::DBusProxy>>,
    waker: RefCell<Option<Waker>>,
    gnome: RefCell<Option<gio::Settings>>,
    zoom: gtk4::CssProvider,
    inks: gtk4::CssProvider,
}

const NAMESPACE: &str = "org.freedesktop.appearance";
const KEY: &str = "color-scheme";

/// `color-scheme` 1 means prefer dark; 0 (no preference) and 2 are light.
fn scheme_is_dark(v: &glib::Variant) -> Option<bool> {
    let mut v = v.clone();
    // `Read` nests the value in two variants, `ReadOne` in one.
    while v.type_() == glib::VariantTy::VARIANT {
        v = v.as_variant()?;
    }
    v.get::<u32>().map(|n| n == 1)
}

/// The colors of error texts, an entry's included, of links and of dim labels
/// and lines, which GTK draws at 55 % opacity. On a selected row a dim label
/// takes the row's text color, since the gray is weak on the accent, and a dim
/// (disabled) line keeps GTK's opacity. A column header takes the full text color
/// under the pointer or while pressed.
fn ink_css(dark: bool) -> String {
    format!(
        "window.qconvoy label.error, window.qconvoy entry.error {{ color: {}; }} \
         window.qconvoy button.link {{ color: {}; }} \
         window.qconvoy columnview > header > button {{ color: {hint}; }} \
         window.qconvoy columnview > header > button:hover, \
         window.qconvoy columnview > header > button:active {{ color: inherit; }} \
         window.qconvoy .dim-label {{ color: {hint}; opacity: 1; }} \
         window.qconvoy row:selected .dim-label {{ color: inherit; }} \
         window.qconvoy row:selected box.dim-label {{ opacity: 0.55; }}",
        Ink::Error.css(dark, false),
        Ink::Link.css(dark, false),
        hint = Ink::Hint.css(dark, false)
    )
}

impl ThemeFollow {
    /// Starts following the desktop; `on_change` receives the resolved
    /// darkness after each change. Call after GTK is initialized.
    pub fn new(on_change: impl Fn(bool) + 'static) -> Rc<ThemeFollow> {
        let (zoom, inks) = (gtk4::CssProvider::new(), gtk4::CssProvider::new());
        if let Some(display) = gdk::Display::default() {
            for provider in [&zoom, &inks] {
                gtk4::style_context_add_provider_for_display(
                    &display,
                    provider,
                    gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,
                );
            }
        }
        let follow = Rc::new(ThemeFollow {
            theme: Cell::new(Theme::System),
            desktop_dark: Cell::new(None),
            on_change: RefCell::new(Some(Box::new(on_change))),
            proxy: RefCell::new(None),
            waker: RefCell::new(None),
            gnome: RefCell::new(None),
            zoom,
            inks,
        });
        let weak = Rc::downgrade(&follow);
        gio::DBusProxy::for_bus(
            gio::BusType::Session,
            gio::DBusProxyFlags::DO_NOT_AUTO_START,
            None,
            "org.freedesktop.portal.Desktop",
            "/org/freedesktop/portal/desktop",
            "org.freedesktop.portal.Settings",
            gio::Cancellable::NONE,
            move |proxy| match (weak.upgrade(), proxy) {
                (Some(follow), Ok(proxy)) => follow.connect(&proxy, Rc::downgrade(&follow)),
                (follow, Err(e)) => {
                    log::info!("settings portal unavailable: {}", e.message());
                    if let Some(follow) = follow {
                        follow.gnome_fallback();
                    }
                }
                (None, Ok(_)) => {}
            },
        );
        follow
    }

    fn connect(&self, proxy: &gio::DBusProxy, weak: Weak<ThemeFollow>) {
        // The proxy's signal handler must be `Send`: it records the new
        // value and wakes the UI thread, which applies it.
        let changed: Arc<Mutex<Option<Option<bool>>>> = Arc::new(Mutex::new(None));
        let read = Arc::clone(&changed);
        let on_wake = weak.clone();
        let waker = Waker::new(move || {
            let value = read.lock().unwrap_or_else(PoisonError::into_inner).take();
            if let (Some(follow), Some(dark)) = (on_wake.upgrade(), value) {
                follow.desktop(dark);
            }
        });
        let wake = waker.clone();
        proxy.connect_g_signal(move |_, _, name, params| {
            if name != "SettingChanged" {
                return;
            }
            let (Some(ns), Some(key), Some(value)) = (
                params
                    .try_child_value(0)
                    .and_then(|v| v.str().map(str::to_string)),
                params
                    .try_child_value(1)
                    .and_then(|v| v.str().map(str::to_string)),
                params.try_child_value(2),
            ) else {
                return;
            };
            if ns == NAMESPACE && key == KEY {
                *changed.lock().unwrap_or_else(PoisonError::into_inner) =
                    Some(scheme_is_dark(&value));
                wake.wake();
            }
        });
        *self.waker.borrow_mut() = Some(waker);
        proxy.call(
            "ReadOne",
            Some(&(NAMESPACE, KEY).to_variant()),
            gio::DBusCallFlags::NONE,
            2000,
            gio::Cancellable::NONE,
            move |reply| match (weak.upgrade(), reply) {
                (Some(follow), Ok(reply)) => {
                    follow.desktop(reply.try_child_value(0).and_then(|v| scheme_is_dark(&v)));
                }
                (follow, Err(e)) => {
                    log::info!("color scheme not read from the portal: {}", e.message());
                    if let Some(follow) = follow {
                        follow.gnome_fallback();
                    }
                }
                (None, Ok(_)) => {}
            },
        );
        *self.proxy.borrow_mut() = Some(proxy.clone());
    }

    /// Reads GNOME's `org.gnome.desktop.interface color-scheme` and follows
    /// its changes, where the schema is installed. Used when the portal
    /// refuses: it reads `/proc/<pid>/root`, which a process that turned
    /// off core dumps (`PR_SET_DUMPABLE` 0) does not expose.
    fn gnome_fallback(self: &Rc<Self>) {
        const SCHEMA: &str = "org.gnome.desktop.interface";
        let has_key = gio::SettingsSchemaSource::default()
            .and_then(|source| source.lookup(SCHEMA, true))
            .is_some_and(|schema| schema.has_key(KEY));
        if !has_key || self.gnome.borrow().is_some() {
            return;
        }
        let settings = gio::Settings::new(SCHEMA);
        let read = |s: &gio::Settings| Some(s.string(KEY) == "prefer-dark");
        self.desktop(read(&settings));
        let weak = Rc::downgrade(self);
        settings.connect_changed(Some(KEY), move |s, _| {
            if let Some(follow) = weak.upgrade() {
                follow.desktop(read(s));
            }
        });
        *self.gnome.borrow_mut() = Some(settings);
    }

    fn desktop(&self, dark: Option<bool>) {
        if self.desktop_dark.get() != dark {
            log::info!("desktop color scheme: dark {dark:?}");
        }
        self.desktop_dark.set(dark);
        if self.theme.get() == Theme::System {
            self.apply(Theme::System);
        }
    }

    /// True when `theme` resolves to dark now.
    pub fn resolves_dark(&self, theme: Theme) -> bool {
        match theme {
            Theme::Light => false,
            Theme::Dark => true,
            Theme::System => self.desktop_dark.get().unwrap_or(false),
        }
    }

    /// Applies `theme` to every window of the program at once.
    pub fn apply(&self, theme: Theme) {
        self.theme.set(theme);
        let dark = self.resolves_dark(theme);
        if let Some(settings) = gtk4::Settings::default() {
            settings.set_gtk_application_prefer_dark_theme(dark);
        }
        self.inks.load_from_string(&ink_css(dark));
        if let Some(on_change) = self.on_change.borrow().as_ref() {
            on_change(dark);
        }
    }

    /// True when the applied theme is dark.
    pub fn dark(&self) -> bool {
        self.resolves_dark(self.theme.get())
    }

    /// Sets the zoom in percent on every window with the `qconvoy` class.
    pub fn zoom(&self, percent: u16) {
        self.zoom
            .load_from_string(&format!("window.qconvoy {{ font-size: {percent}%; }}"));
    }

    /// Stops following the desktop.
    pub fn stop(&self) {
        self.on_change.borrow_mut().take();
        self.proxy.borrow_mut().take();
        self.gnome.borrow_mut().take();
        if let Some(w) = self.waker.borrow_mut().take() {
            w.dispose();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn color_scheme_one_is_dark() {
        let one = glib::Variant::from_variant(&1u32.to_variant());
        assert_eq!(scheme_is_dark(&one), Some(true));
        let nested = glib::Variant::from_variant(&glib::Variant::from_variant(&2u32.to_variant()));
        assert_eq!(scheme_is_dark(&nested), Some(false));
        assert_eq!(scheme_is_dark(&0u32.to_variant()), Some(false));
        assert_eq!(scheme_is_dark(&"x".to_variant()), None);
    }
}
