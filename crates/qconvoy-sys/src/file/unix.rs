//! `open(2)` with `O_NOFOLLOW` or `O_NONBLOCK` through rustix.

use std::fs::File;
use std::io;
use std::path::Path;

use rustix::fs::{Mode, OFlags, fcntl_getfl, fcntl_setfl, open};
use rustix::io::Errno;

pub(super) fn open_no_follow(path: &Path) -> io::Result<File> {
    // O_NONBLOCK has no effect on reads of a regular file.
    let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
    match open(path, flags, Mode::empty()) {
        Ok(fd) => Ok(File::from(fd)),
        Err(Errno::LOOP) => Err(super::link_error()),
        Err(e) => Err(e.into()),
    }
}

pub(super) fn open_regular(path: &Path) -> io::Result<File> {
    let flags = OFlags::RDONLY | OFlags::NONBLOCK | OFlags::CLOEXEC;
    let fd = match open(path, flags, Mode::empty()) {
        Ok(fd) => fd,
        // A socket fails the open (ENXIO on Linux).
        Err(e) => {
            return Err(match std::fs::metadata(path) {
                Ok(m) if !m.is_file() => super::not_regular(),
                _ => e.into(),
            });
        }
    };
    let file = File::from(fd);
    if !file.metadata()?.is_file() {
        return Err(super::not_regular());
    }
    fcntl_setfl(&file, fcntl_getfl(&file)?.difference(OFlags::NONBLOCK))?;
    Ok(file)
}

#[cfg(test)]
mod tests {
    use std::io::Read;
    use std::time::{Duration, Instant};

    use super::*;

    struct Dir(std::path::PathBuf);

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn dir(tag: &str) -> Dir {
        let d = std::env::temp_dir().join(format!("qconvoy-sys-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        Dir(d)
    }

    #[test]
    fn a_regular_file_opens_in_blocking_mode() {
        let d = dir("regular");
        let path = d.0.join("key");
        std::fs::write(&path, b"text").unwrap();
        let mut file = open_regular(&path).unwrap();
        assert!(!fcntl_getfl(&file).unwrap().contains(OFlags::NONBLOCK));
        let mut text = String::new();
        file.read_to_string(&mut text).unwrap();
        assert_eq!(text, "text");
    }

    #[test]
    fn a_fifo_without_a_writer_is_refused_at_once() {
        let d = dir("fifo");
        let path = d.0.join("key.fifo");
        let made = std::process::Command::new("mkfifo").arg(&path).status();
        assert!(made.unwrap().success());
        let start = Instant::now();
        let err = open_regular(&path).unwrap_err();
        assert!(
            start.elapsed() < Duration::from_secs(2),
            "{:?}",
            start.elapsed()
        );
        assert_eq!(err.to_string(), "not a regular file");
    }

    #[test]
    fn a_directory_a_device_and_a_socket_are_refused() {
        let d = dir("special");
        let socket = d.0.join("key.sock");
        let _listener = std::os::unix::net::UnixListener::bind(&socket).unwrap();
        for path in [d.0.as_path(), Path::new("/dev/null"), &socket] {
            let err = open_regular(path).unwrap_err();
            assert_eq!(err.to_string(), "not a regular file", "{}", path.display());
        }
    }

    #[test]
    fn a_link_to_a_file_is_followed() {
        let d = dir("link");
        let target = d.0.join("key");
        std::fs::write(&target, b"text").unwrap();
        let link = d.0.join("link");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        assert!(open_regular(&link).is_ok());
    }
}
