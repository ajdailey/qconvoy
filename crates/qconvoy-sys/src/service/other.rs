//! macOS and other Unix: no service.

use std::io;
use std::path::Path;

use super::{Host, Paths, ServiceMain, Spec, unsupported};

pub(super) struct Other;

impl Host for Other {
    fn paths(&self) -> io::Result<Paths> {
        Err(unsupported())
    }

    fn elevated(&self) -> io::Result<bool> {
        Err(unsupported())
    }

    fn installed(&self) -> io::Result<bool> {
        Err(unsupported())
    }

    fn install(&self, _spec: &Spec<'_>) -> io::Result<Vec<String>> {
        Err(unsupported())
    }

    fn start(&self) -> io::Result<()> {
        Err(unsupported())
    }

    fn remove(&self, _exe: &Path) -> io::Result<Vec<String>> {
        Err(unsupported())
    }

    fn dispatch(&self, _main: ServiceMain) -> io::Result<u8> {
        Err(unsupported())
    }
}
