//! Placement of a verified staging file under its landed name, and the probe
//! that chooses the placement mode when the receiver binds.
//!
//! Both modes are create-only: a file under the landed name is never
//! replaced. [`Placement::Rename`] moves the file in one step, so a crash
//! leaves either the staging name or the landed name. [`Placement::Link`]
//! leaves both names between the hard link and the staging removal.

use std::io;
use std::path::{Path, PathBuf};

use log::warn;

use crate::durable::{self, remove, sync_parent};
use crate::platform::platform;

/// How a staged file is placed under its landed name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Placement {
    /// A no-replace rename ([`qconvoy_sys::file::rename_no_replace`]).
    Rename,
    /// A hard link, then removal of the staging name; used where the
    /// no-replace rename is unsupported.
    Link,
}

impl Placement {
    /// Places `staging` under `target`, failing with `AlreadyExists` when
    /// `target` exists. Once the file is under `target`, a failure to remove
    /// or sync the staging name is logged, not returned, so the landing is
    /// completed and never repeated under another name.
    pub(crate) fn place(self, staging: &Path, target: &Path) -> io::Result<()> {
        #[cfg(test)]
        tests::before_place(target);
        match self {
            Placement::Rename => {
                durable::rename_no_replace(staging, target)?;
                if let Err(e) = sync_parent(staging) {
                    warn!("cannot sync {}: {e}", staging.display());
                }
            }
            Placement::Link => {
                durable::hard_link(staging, target)?;
                if let Err(e) = remove(staging) {
                    warn!("cannot remove {}: {e}", staging.display());
                }
            }
        }
        Ok(())
    }
}

/// Chooses the placement mode for files moving from `staging` to `landing`,
/// then syncs `landing`, `staging` and each of `dirs`. [`Placement::Rename`]
/// when a no-replace rename between the two directories works and refuses an
/// existing target; [`Placement::Link`] when that rename is `Unsupported` or
/// replaced the target, and a hard link works. Fails when neither works (the
/// two directories on different file systems, or a file system with neither
/// call) or when a directory sync fails.
pub fn probe(staging: &Path, landing: &Path, dirs: &[PathBuf]) -> io::Result<Placement> {
    let key = crate::clock::random_key()?;
    let token = crate::hex::encode(key.get(..8).unwrap_or_default());
    let src = staging.join(format!(".probe-{token}"));
    let dst = landing.join(format!(".qconvoy-probe-{token}"));
    let taken = landing.join(format!(".qconvoy-probe-{token}-taken"));
    let mode = try_modes(&src, &dst, &taken);
    for path in [&src, &dst, &taken] {
        let _ = remove(path);
    }
    let mode = mode.map_err(|e| {
        io::Error::new(
            e.kind(),
            format!(
                "staging {} and landing {} must be on one file system that supports a \
                 no-replace rename or a hard link: {e}",
                staging.display(),
                landing.display()
            ),
        )
    })?;
    for dir in [landing, staging]
        .into_iter()
        .chain(dirs.iter().map(PathBuf::as_path))
    {
        platform().sync_dir(dir).map_err(|e| {
            io::Error::new(
                e.kind(),
                format!("directory sync of {} fails: {e}", dir.display()),
            )
        })?;
    }
    Ok(mode)
}

fn try_modes(src: &Path, dst: &Path, taken: &Path) -> io::Result<Placement> {
    drop(durable::create_new(src)?);
    drop(durable::create_new(taken)?);
    match durable::rename_no_replace(src, taken) {
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
            return durable::rename_no_replace(src, dst).map(|()| Placement::Rename);
        }
        Err(e) if e.kind() == io::ErrorKind::Unsupported => {}
        Err(e) => return Err(e),
        // The target was replaced: the rename is not create-only here.
        Ok(()) => drop(durable::create_new(src)?),
    }
    durable::hard_link(src, dst).map(|()| Placement::Link)
}

#[cfg(test)]
pub(crate) mod tests {
    use std::cell::RefCell;

    use super::*;
    use crate::testutil::TempDir;

    /// Called with the target before each placement on this thread.
    pub(crate) type Hook = Box<dyn Fn(&Path)>;

    thread_local! {
        static BEFORE_PLACE: RefCell<Option<Hook>> = const { RefCell::new(None) };
    }

    /// Runs `f` before each placement on this thread until the returned
    /// guard drops.
    pub(crate) fn on_place(f: Hook) -> impl Drop {
        BEFORE_PLACE.with(|h| *h.borrow_mut() = Some(f));
        struct Clear;
        impl Drop for Clear {
            fn drop(&mut self) {
                BEFORE_PLACE.with(|h| *h.borrow_mut() = None);
            }
        }
        Clear
    }

    pub(super) fn before_place(target: &Path) {
        BEFORE_PLACE.with(|h| {
            if let Some(f) = &*h.borrow() {
                f(target);
            }
        });
    }

    #[test]
    fn the_probe_chooses_the_no_replace_rename_and_leaves_nothing_behind() {
        let dir = TempDir::new("probe");
        let (staging, landing) = (dir.path().join("s"), dir.path().join("l"));
        std::fs::create_dir_all(&staging).unwrap();
        std::fs::create_dir_all(&landing).unwrap();
        assert_eq!(probe(&staging, &landing, &[]).unwrap(), Placement::Rename);
        assert_eq!(std::fs::read_dir(&staging).unwrap().count(), 0);
        assert_eq!(std::fs::read_dir(&landing).unwrap().count(), 0);
    }

    #[test]
    fn the_probe_fails_on_a_directory_that_cannot_be_synced() {
        let dir = TempDir::new("probe-sync");
        let (staging, landing) = (dir.path().join("s"), dir.path().join("l"));
        std::fs::create_dir_all(&staging).unwrap();
        std::fs::create_dir_all(&landing).unwrap();
        let err = probe(&staging, &landing, &[dir.path().join("absent")]).unwrap_err();
        assert!(err.to_string().contains("directory sync"), "{err}");
    }

    #[test]
    fn both_modes_refuse_an_existing_target() {
        for mode in [Placement::Rename, Placement::Link] {
            let dir = TempDir::new("place");
            let (staging, target) = (dir.path().join("s.part"), dir.path().join("t"));
            std::fs::write(&staging, b"new").unwrap();
            std::fs::write(&target, b"old").unwrap();
            let err = mode.place(&staging, &target).unwrap_err();
            assert_eq!(err.kind(), io::ErrorKind::AlreadyExists, "{mode:?}");
            assert_eq!(std::fs::read(&target).unwrap(), b"old", "{mode:?}");
            assert!(staging.exists(), "{mode:?}");
        }
    }
}
