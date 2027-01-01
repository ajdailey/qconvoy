//! The registry reads of the service: one text value, and the texts of a key.

#![allow(unsafe_code, reason = "Win32 registry calls")]

use std::io;
use std::ptr;

use windows_sys::Win32::Foundation::{ERROR_MORE_DATA, ERROR_NO_MORE_ITEMS, ERROR_SUCCESS};
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_LOCAL_MACHINE, KEY_QUERY_VALUE, REG_SZ, RRF_NOEXPAND, RRF_RT_REG_EXPAND_SZ,
    RRF_RT_REG_SZ, RegCloseKey, RegEnumValueW, RegGetValueW, RegOpenKeyExW,
};

use super::windows::{wide_str, windows_dir};

/// The most values of a key that are read.
const MAX_VALUES: u32 = 65_536;
/// Characters for a value's name, more than the registry allows.
const MAX_NAME: usize = 16_384;

fn failure(status: u32) -> io::Error {
    io::Error::from_raw_os_error(i32::try_from(status).unwrap_or_default())
}

fn text(buffer: &[u16]) -> String {
    let len = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
    String::from_utf16_lossy(buffer.get(..len).unwrap_or_default())
}

/// `text` with `%SystemDrive%` or `%SystemRoot%` at its start replaced by the
/// folder Windows reports: the environment of an elevated program can name others.
fn expanded(text: String) -> io::Result<String> {
    let Some((name, rest)) = text.strip_prefix('%').and_then(|t| t.split_once('%')) else {
        return Ok(text);
    };
    let drive = name.eq_ignore_ascii_case("SystemDrive");
    if !drive && !name.eq_ignore_ascii_case("SystemRoot") {
        return Ok(text);
    }
    let root = windows_dir()?.display().to_string();
    let folder = if drive { root.get(..2) } else { Some(&*root) };
    Ok(format!("{}{rest}", folder.unwrap_or_default()))
}

/// A `REG_SZ` or `REG_EXPAND_SZ` value under `HKLM\key`, [`expanded`].
pub(super) fn value(key: &str, value: &str) -> io::Result<String> {
    let (k, v) = (wide_str(key), wide_str(value));
    let mut buffer = vec![0u16; 1024];
    let mut bytes = 2048u32;
    // SAFETY: `buffer` holds `bytes` bytes; the names are NUL-terminated.
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            k.as_ptr(),
            v.as_ptr(),
            RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ | RRF_NOEXPAND,
            ptr::null_mut(),
            buffer.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    if status != ERROR_SUCCESS {
        return Err(failure(status));
    }
    expanded(text(&buffer))
}

/// True for a folder from the root of a drive, such as `C:\ProgramData`, without
/// a variable in it.
fn is_full_folder(text: &str) -> bool {
    matches!(text.as_bytes(), [drive, b':', b'\\', _, ..] if drive.is_ascii_alphabetic())
        && !text.contains('%')
}

/// [`value`] for a value that names a folder; an error when it is not
/// [`is_full_folder`].
pub(super) fn folder(key: &str, name: &str) -> io::Result<String> {
    let text = value(key, name)?;
    if is_full_folder(&text) {
        return Ok(text);
    }
    Err(io::Error::new(
        io::ErrorKind::InvalidData,
        format!("{name} in HKLM\\{key} is \"{text}\", not the full path of a folder"),
    ))
}

struct Key(HKEY);

impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: the key came from RegOpenKeyExW and is closed once.
        unsafe { RegCloseKey(self.0) };
    }
}

/// Calls `each` with every `REG_SZ` value of `HKLM\key` that has at most
/// `longest` characters. An error for a key past [`MAX_VALUES`].
pub(super) fn values(key: &str, longest: usize, mut each: impl FnMut(&str)) -> io::Result<()> {
    let name = wide_str(key);
    let mut open = ptr::null_mut();
    // SAFETY: `name` is NUL-terminated and `open` receives the handle.
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            name.as_ptr(),
            0,
            KEY_QUERY_VALUE,
            &mut open,
        )
    };
    if status != ERROR_SUCCESS {
        return Err(failure(status));
    }
    let key = Key(open);
    let (mut name, mut data) = (vec![0u16; MAX_NAME], vec![0u16; longest]);
    let size = u32::try_from(longest.saturating_mul(2)).map_err(io::Error::other)?;
    let name_size = u32::try_from(MAX_NAME).map_err(io::Error::other)?;
    for index in 0..MAX_VALUES {
        let (mut chars, mut kind, mut bytes) = (name_size, 0, size);
        // SAFETY: `name` holds `chars` characters and `data` holds `bytes`
        // bytes.
        let status = unsafe {
            RegEnumValueW(
                key.0,
                index,
                name.as_mut_ptr(),
                &mut chars,
                ptr::null(),
                &mut kind,
                data.as_mut_ptr().cast(),
                &mut bytes,
            )
        };
        match status {
            ERROR_SUCCESS if kind == REG_SZ => {
                each(&text(data.get(..bytes as usize / 2).unwrap_or_default()));
            }
            // A longer value, or another type.
            ERROR_SUCCESS | ERROR_MORE_DATA => {}
            ERROR_NO_MORE_ITEMS => return Ok(()),
            other => return Err(failure(other)),
        }
    }
    Err(io::Error::other("the registry key has too many values"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_values_of_a_key_are_read_within_the_length_given() {
        let key = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
        let system = value(key, "SystemRoot").unwrap();
        let read = |longest| {
            let mut found = Vec::new();
            values(key, longest, |text| found.push(text.to_string())).unwrap();
            found
        };
        assert!(read(4096).contains(&system));
        assert!(read(4).iter().all(|text| text.len() <= 4));
        assert!(values(r"SOFTWARE\QConvoyMock", 4096, |_| {}).is_err());
    }

    #[test]
    fn a_value_starts_with_the_folders_windows_reports() {
        let root = value(
            r"SOFTWARE\Microsoft\Windows NT\CurrentVersion",
            "SystemRoot",
        )
        .unwrap();
        let drive = &root[..2];
        for (text, want) in [
            (
                r"%SystemDrive%\ProgramData",
                format!(r"{drive}\ProgramData"),
            ),
            (r"%systemroot%\mock", format!(r"{root}\mock")),
            (r"C:\mock%SystemDrive%", r"C:\mock%SystemDrive%".into()),
            (r"%TEMP%\mock", r"%TEMP%\mock".into()),
            ("%", "%".into()),
        ] {
            let got = expanded(text.into()).unwrap();
            assert!(got.eq_ignore_ascii_case(&want), "{got} {want}");
        }
        let profiles = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\ProfileList";
        assert!(!value(profiles, "ProgramData").unwrap().contains('%'));
        assert_eq!(
            folder(profiles, "ProgramData").unwrap(),
            value(profiles, "ProgramData").unwrap()
        );
        let edition = folder(
            r"SOFTWARE\Microsoft\Windows NT\CurrentVersion",
            "CurrentBuild",
        );
        assert_eq!(edition.unwrap_err().kind(), io::ErrorKind::InvalidData);
    }

    #[test]
    fn a_folder_value_is_a_full_path_without_a_variable() {
        assert!(is_full_folder(r"C:\ProgramData"));
        for text in [
            "",
            "C:",
            r"C:\",
            "C:mock",
            "ProgramData",
            r"\ProgramData",
            r"\\mock\share",
            r"%MOCK%\x",
            r"C:\%MOCK%",
        ] {
            assert!(!is_full_folder(text), "{text:?}");
        }
    }

    #[test]
    fn the_firewall_rules_of_windows_parse() {
        let mut allowed = 0;
        values(super::super::windows::RULES, 4096, |text| {
            allowed += u32::from(text.contains("|Action=Allow|") && text.contains("|Name="));
        })
        .unwrap();
        assert!(allowed > 0);
    }
}
