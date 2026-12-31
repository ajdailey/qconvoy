//! The real commands and ownership changes.

use std::fs::{self, File};
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::process::Command;

use super::{ACCOUNT, Ops, Owner};

pub(super) struct System;

impl Ops for System {
    fn run(&self, program: &str, args: &[&str]) -> io::Result<()> {
        let status = Command::new(program)
            .args(args)
            .status()
            .map_err(|e| io::Error::new(e.kind(), format!("{program}: {e}")))?;
        if status.success() {
            Ok(())
        } else {
            Err(io::Error::other(format!(
                "{program} {}: {status}",
                args.join(" ")
            )))
        }
    }

    fn output(&self, program: &str, args: &[&str]) -> io::Result<String> {
        let out = Command::new(program)
            .args(args)
            .output()
            .map_err(|e| io::Error::new(e.kind(), format!("{program}: {e}")))?;
        if out.status.success() {
            Ok(String::from_utf8_lossy(&out.stdout).into_owned())
        } else {
            Err(io::Error::other(format!(
                "{program} {}: {}: {}",
                args.join(" "),
                out.status,
                String::from_utf8_lossy(&out.stderr).trim()
            )))
        }
    }

    fn chown(&self, file: &File, owner: Owner) -> io::Result<()> {
        let (uid, gid) = match owner {
            Owner::Root => (0, 0),
            Owner::RootGroup => (0, lookup(Path::new("/etc/group"), ACCOUNT, 2)?),
            Owner::Service => (
                lookup(Path::new("/etc/passwd"), ACCOUNT, 2)?,
                lookup(Path::new("/etc/group"), ACCOUNT, 2)?,
            ),
        };
        std::os::unix::fs::fchown(file, Some(uid), Some(gid))
    }

    fn owner(&self, path: &Path) -> io::Result<u32> {
        Ok(fs::metadata(path)?.uid())
    }

    /// The running image, whatever `exe` names by now.
    fn open_exe(&self, _exe: &Path) -> io::Result<File> {
        File::open("/proc/self/exe")
    }

    fn euid(&self) -> u32 {
        rustix::process::geteuid().as_raw()
    }
}

/// Field `field` of the `name` line of a colon-separated database such as
/// `/etc/passwd`, as a number.
pub(super) fn lookup(db: &Path, name: &str, field: usize) -> io::Result<u32> {
    let text = fs::read_to_string(db)?;
    text.lines()
        .map(|l| l.split(':').collect::<Vec<_>>())
        .find(|f| f.first() == Some(&name))
        .and_then(|f| f.get(field).and_then(|v| v.parse().ok()))
        .ok_or_else(|| io::Error::other(format!("no {name} entry in {}", db.display())))
}
