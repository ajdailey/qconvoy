//! Opening a URL, a folder or a file's folder through `NSWorkspace`, which
//! hands the request to Launch Services and returns without waiting for
//! the browser or the Finder.

use std::path::Path;
use std::time::Duration;

use objc2_app_kit::NSWorkspace;
use objc2_foundation::{NSArray, NSString, NSURL};

/// How long the busy display shows after an open starts.
pub const OPEN_BUSY: Duration = Duration::from_secs(1);

/// Opens `url` in the default browser.
pub fn url(url: &str) -> Result<(), String> {
    let u = NSURL::URLWithString(&NSString::from_str(url)).ok_or("not a URL")?;
    open(&u)
}

/// Opens the folder `path` in the Finder.
pub fn folder(path: &Path) -> Result<(), String> {
    let u = NSURL::from_directory_path(path).ok_or("not a folder path")?;
    open(&u)
}

/// Shows `path` selected in its folder in the Finder.
pub fn containing_folder(path: &Path) -> Result<(), String> {
    let u = NSURL::from_file_path(path).ok_or("not a file path")?;
    NSWorkspace::sharedWorkspace()
        .activateFileViewerSelectingURLs(&NSArray::from_retained_slice(&[u]));
    Ok(())
}

fn open(u: &NSURL) -> Result<(), String> {
    if NSWorkspace::sharedWorkspace().openURL(u) {
        Ok(())
    } else {
        Err("no application opened it".into())
    }
}
