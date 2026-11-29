//! Opening a URL, a folder or a file's folder through the desktop, without
//! waiting: GTK's launchers run asynchronously and report a failure to
//! `fail`.

use std::path::Path;

use gtk4::{gio, glib};

/// How long the busy cursor shows after an open starts.
pub const OPEN_BUSY: std::time::Duration = std::time::Duration::from_secs(1);

/// Opens `uri` in the default browser.
pub fn uri(owner: &gtk4::Window, uri: &str, fail: impl Fn(String) + 'static) {
    gtk4::UriLauncher::new(uri).launch(Some(owner), gio::Cancellable::NONE, move |r| {
        if let Err(e) = r {
            fail(e.message().to_string());
        }
    });
}

/// Opens the folder `dir` in the file manager.
pub fn folder(owner: &gtk4::Window, dir: &Path, fail: impl Fn(String) + 'static) {
    let file = gio::File::for_path(dir);
    gtk4::FileLauncher::new(Some(&file)).launch(Some(owner), gio::Cancellable::NONE, move |r| {
        if let Err(e) = r {
            fail(e.message().to_string());
        }
    });
}

/// Shows `path` selected in its folder.
pub fn containing_folder(owner: &gtk4::Window, path: &Path, fail: impl Fn(String) + 'static) {
    let file = gio::File::for_path(path);
    gtk4::FileLauncher::new(Some(&file)).open_containing_folder(
        Some(owner),
        gio::Cancellable::NONE,
        move |r: Result<(), glib::Error>| {
            if let Err(e) = r {
                fail(e.message().to_string());
            }
        },
    );
}
