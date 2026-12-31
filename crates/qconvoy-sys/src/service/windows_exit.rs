//! The exit codes a stopped service reports. The service control manager
//! writes the message Windows has for the code into the system event log, so
//! a small code of QConvoy's own reads there as an unrelated file error.

/// `ERROR_SERVICE_SPECIFIC_ERROR`: the service-specific code holds the error.
const SPECIFIC: u32 = 1066;
/// `ERROR_BAD_CONFIGURATION`: "The configuration data for this product is
/// corrupt."
const BAD_CONFIGURATION: u32 = 1610;
/// The bit no Windows error code has set: the event prints the number.
const APPLICATION: u32 = 0x2000_0000;
/// The CLI's exit code for a command line or configuration it cannot use.
const USAGE: u8 = 2;

#[cfg(windows)]
const _: () = {
    use windows_sys::Win32::Foundation::{ERROR_BAD_CONFIGURATION, ERROR_SERVICE_SPECIFIC_ERROR};
    assert!(SPECIFIC == ERROR_SERVICE_SPECIFIC_ERROR);
    assert!(BAD_CONFIGURATION == ERROR_BAD_CONFIGURATION);
};

/// `dwWin32ExitCode` and `dwServiceSpecificExitCode` for QConvoy's `exit`
/// code. The first is nonzero for every failure, which the recovery actions
/// need.
pub(super) fn to_windows(exit: u8) -> (u32, u32) {
    match exit {
        0 => (0, 0),
        USAGE => (BAD_CONFIGURATION, 0),
        other => (SPECIFIC, APPLICATION | u32::from(other)),
    }
}

/// The exit code for the operator: QConvoy's own where [`to_windows`] made
/// the pair, else the Windows error, such as 1067 for a service process that
/// ended without a report.
pub(super) fn describe(win32: u32, specific: u32) -> String {
    match (0..=u8::MAX).find(|&exit| to_windows(exit) == (win32, specific)) {
        Some(exit) => format!("exit code {exit}"),
        None if win32 == SPECIFIC => format!("Windows error {win32}, service error {specific}"),
        None => format!("Windows error {win32}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_exit_code_reports_its_own_cause_or_none_and_reads_back() {
        for exit in 0..=u8::MAX {
            let (win32, specific) = to_windows(exit);
            assert_eq!(win32 == 0, exit == 0, "exit {exit}");
            assert_eq!(describe(win32, specific), format!("exit code {exit}"));
            // Only the configuration error has a Windows message.
            match exit {
                0 => assert_eq!((win32, specific), (0, 0)),
                2 => assert_eq!((win32, specific), (1610, 0)),
                _ => assert_eq!((win32, specific), (1066, 0x2000_0000 + u32::from(exit))),
            }
        }
    }

    #[test]
    fn a_code_windows_set_is_not_printed_as_an_exit_code() {
        assert_eq!(describe(1067, 0), "Windows error 1067");
        assert_eq!(describe(1066, 2), "Windows error 1066, service error 2");
    }
}
