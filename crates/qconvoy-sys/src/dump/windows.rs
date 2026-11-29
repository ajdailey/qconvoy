//! Windows: `SEM_NOGPFAULTERRORBOX` in the process error mode, so Windows
//! Error Reporting is not invoked for an unhandled fault and writes no dump.
//! The mode is per process and leaves no system setting behind, unlike
//! `WerAddExcludedApplication`, which writes the registry.

#![allow(unsafe_code, reason = "Win32 error-mode calls")]

use std::io;

use windows_sys::Win32::System::Diagnostics::Debug::{
    GetErrorMode, SEM_NOGPFAULTERRORBOX, SetErrorMode,
};

pub struct Windows;

impl super::CoreDumps for Windows {
    fn disable(&self) -> io::Result<()> {
        // SAFETY: no arguments; reads the process error mode.
        let mode = unsafe { GetErrorMode() };
        // SAFETY: a plain flag value; the other bits are kept.
        unsafe { SetErrorMode(mode | SEM_NOGPFAULTERRORBOX) };
        // SAFETY: as above.
        if unsafe { GetErrorMode() } & SEM_NOGPFAULTERRORBOX == 0 {
            return Err(io::Error::other(
                "SetErrorMode SEM_NOGPFAULTERRORBOX not set",
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use windows_sys::Win32::System::Diagnostics::Debug::{GetErrorMode, SEM_NOGPFAULTERRORBOX};

    use crate::dump::core_dumps;

    #[test]
    fn disable_sets_sem_nogpfaulterrorbox() {
        core_dumps().disable().unwrap();
        // SAFETY: no arguments; reads the process error mode.
        let mode = unsafe { GetErrorMode() };
        assert_ne!(mode & SEM_NOGPFAULTERRORBOX, 0);
    }
}
