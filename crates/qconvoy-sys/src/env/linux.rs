//! The Linux environment write, after counting `/proc/self/task`.

#![allow(unsafe_code, reason = "std::env::set_var is unsafe in edition 2024")]

use std::ffi::OsStr;
use std::io;

/// Linux.
pub struct Linux;

impl super::Environment for Linux {
    fn set_alone(&self, name: &str, value: &OsStr) -> io::Result<()> {
        let threads = std::fs::read_dir("/proc/self/task")?.count();
        if threads != 1 {
            return Err(io::Error::other(format!(
                "{name} not set: the process runs {threads} threads"
            )));
        }
        // SAFETY: the process runs one thread, this one, so no other thread
        // reads or writes the environment during the call, and none can
        // start until it returns.
        unsafe { std::env::set_var(name, value) };
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::env::Environment;

    #[test]
    fn a_second_thread_refuses_the_write() {
        // The test harness runs each test on its own thread beside main.
        let e = Linux
            .set_alone("QCONVOY_SYS_ENV_TEST", OsStr::new("1"))
            .unwrap_err();
        assert!(e.to_string().contains("threads"), "{e}");
        assert!(std::env::var_os("QCONVOY_SYS_ENV_TEST").is_none());
    }
}
