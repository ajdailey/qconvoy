//! macOS and other Unix: no service.

use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use super::{Change, Host, Lock, Paths, Pending, ServiceMain, Spec, State, Update, unsupported};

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

    fn start(&self, _enable: bool) -> io::Result<()> {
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

impl Change for Other {
    fn check_exe(&self, _exe: &Path, _from: Option<&Path>) -> io::Result<()> {
        Err(unsupported())
    }

    fn check_landing(&self, _landing: &Path, _staging: &Path) -> io::Result<()> {
        Err(unsupported())
    }

    fn update(&self, _exe: &Path, _landing: Option<&Path>) -> io::Result<Update> {
        Err(unsupported())
    }

    fn lock(&self) -> io::Result<Lock> {
        Err(unsupported())
    }

    fn open_file(&self, _file: &Path) -> io::Result<Option<File>> {
        Err(unsupported())
    }

    fn begin(&self, _active: bool) -> io::Result<()> {
        Err(unsupported())
    }

    fn folders(&self, _landing: &Path, _staging: &Path) -> io::Result<Vec<String>> {
        Err(unsupported())
    }

    fn hold(&self, _config: &[u8]) -> io::Result<()> {
        Err(unsupported())
    }

    fn stop(&self) -> io::Result<()> {
        Err(unsupported())
    }

    fn write_program(&self, _update: &Update) -> io::Result<()> {
        Err(unsupported())
    }

    fn write_key(&self, _key: &[u8]) -> io::Result<()> {
        Err(unsupported())
    }

    fn register(
        &self,
        _exe: &Path,
        _port: Option<(u16, u16)>,
        _landing: Option<&Path>,
    ) -> io::Result<Vec<String>> {
        Err(unsupported())
    }

    fn port_note(&self, _port: u16) -> Option<String> {
        None
    }

    fn commit(&self, _config: &[u8]) -> io::Result<()> {
        Err(unsupported())
    }

    fn clean(&self) -> io::Result<()> {
        Err(unsupported())
    }

    fn pending(&self) -> io::Result<Option<Pending>> {
        Err(unsupported())
    }

    fn restore(&self) -> io::Result<()> {
        Err(unsupported())
    }

    fn finish(&self, _used: Option<&[PathBuf]>) -> io::Result<()> {
        Err(unsupported())
    }
}
