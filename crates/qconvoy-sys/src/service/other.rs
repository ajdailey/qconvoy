//! macOS and other Unix: no service.

use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use super::{Host, Paths, ServiceMain, Spec, State, unsupported};

pub(super) struct Other;

impl Host for Other {
    fn paths(&self) -> io::Result<Paths> {
        Err(unsupported())
    }

    fn local(&self, path: &Path) -> PathBuf {
        path.to_path_buf()
    }

    fn elevated(&self) -> io::Result<bool> {
        Err(unsupported())
    }

    fn installed(&self) -> io::Result<bool> {
        Err(unsupported())
    }

    fn staging(&self, _landing: &Path) -> io::Result<PathBuf> {
        Err(unsupported())
    }

    fn install(&self, _spec: &Spec<'_>) -> io::Result<Vec<String>> {
        Err(unsupported())
    }

    fn start(&self) -> io::Result<()> {
        Err(unsupported())
    }

    fn state(&self) -> io::Result<State> {
        Err(unsupported())
    }

    fn manager_log(&self, _since: SystemTime) -> io::Result<Vec<String>> {
        Err(unsupported())
    }

    fn remove(&self, _exe: &Path) -> io::Result<Vec<String>> {
        Err(unsupported())
    }

    fn dispatch(&self, _main: ServiceMain) -> io::Result<u8> {
        Err(unsupported())
    }
}
