//! What a GUI program reads before its window: the command line and the
//! settings directory.
//!
//! The only option is `--settings <dir>` (or `--settings=<dir>`). Without it
//! the settings directory is the binary's directory when that holds
//! `portable.txt` or `qconvoy.toml`, else the per-user directory
//! (`qconvoy_core::settings`).

use std::ffi::OsString;
use std::path::{Path, PathBuf};

pub use qconvoy_core::settings::{Mode, Settings};

/// The command line, without the program name.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Args {
    /// `--settings <dir>`.
    pub settings: Option<PathBuf>,
}

/// The usage line for `program`.
pub fn usage(program: &str) -> String {
    format!("usage: {program} [--settings <dir>]")
}

/// Parses `args`, the program name left out. An unknown or repeated option,
/// or `--settings` without a value, is an error naming it.
pub fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Args, String> {
    let mut out = Args::default();
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        let text = arg.to_string_lossy();
        let value = if text == "--settings" {
            Some(args.next().ok_or("--settings needs a directory")?)
        } else {
            text.strip_prefix("--settings=").map(OsString::from)
        };
        match value {
            Some(_) if out.settings.is_some() => return Err("--settings given twice".into()),
            Some(dir) if dir.is_empty() => return Err("--settings needs a directory".into()),
            Some(dir) => out.settings = Some(PathBuf::from(dir)),
            None => {
                let shown = qconvoy_core::escape::escape(text.as_bytes());
                return Err(format!("unknown option {shown}"));
            }
        }
    }
    Ok(out)
}

/// The settings directory for `args`, with `install_dir` the directory
/// holding the binary; an error when per-user mode applies and the
/// environment names no home directory.
pub fn settings(args: &Args, install_dir: &Path) -> Result<Settings, String> {
    qconvoy_core::settings::resolve(args.settings.as_deref(), install_dir)
        .ok_or_else(|| "no settings directory: set HOME or give --settings <dir>".to_string())
}

/// The settings for the command line `args` of the program `name`, the
/// program name left out. The error is the text a frontend reports before
/// it exits 2: `name: reason`, plus the usage line when `args` does not
/// parse.
pub fn resolve(
    name: &str,
    args: impl IntoIterator<Item = OsString>,
    install_dir: &Path,
) -> Result<Settings, String> {
    let args = parse(args).map_err(|e| format!("{name}: {e}\n{}", usage(name)))?;
    settings(&args, install_dir).map_err(|e| format!("{name}: {e}"))
}

/// Stops the operating system writing a core or crash dump of this
/// process, which would hold the key. Call first in `main`; log a failure
/// once the logger runs.
pub fn disable_core_dumps() -> Result<(), String> {
    qconvoy_sys::dump::core_dumps()
        .disable()
        .map_err(|e| format!("could not turn off core dumps: {e}"))
}

/// The graphics shader cache variables a GUI program points at
/// `<settings>/cache/shaders`, as `(variable, directory)`: Mesa writes
/// `~/.cache/mesa_shader_cache` otherwise (measured), the NVIDIA driver
/// `~/.cache/nvidia` (not measured). Each driver writes its own subfolder, so
/// both share the folder. Empty in per-user mode, and for a variable the
/// environment already sets, even empty.
pub fn cache_env(settings: &Settings, set: impl Fn(&str) -> bool) -> Vec<(&'static str, PathBuf)> {
    if settings.mode == Mode::PerUser {
        return Vec::new();
    }
    let shaders = settings.dir.join("cache").join("shaders");
    [
        ("MESA_SHADER_CACHE_DIR", shaders.clone()),
        ("__GL_SHADER_DISK_CACHE_PATH", shaders),
    ]
    .into_iter()
    .filter(|(name, _)| !set(name))
    .collect()
}

/// Sets [`cache_env`] for this process. Call before the toolkit or any
/// thread starts: the write is refused once a second thread runs. Returns
/// one message per variable not set.
pub fn confine_caches(settings: &Settings) -> Vec<String> {
    let env = qconvoy_sys::env::environment();
    cache_env(settings, |name| std::env::var_os(name).is_some())
        .into_iter()
        .filter_map(|(name, dir)| env.set_alone(name, dir.as_os_str()).err())
        .map(|e| e.to_string())
        .collect()
}

/// The directory holding the running binary; empty when it cannot be found.
pub fn install_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::TempDir;

    fn args(list: &[&str]) -> Result<Args, String> {
        parse(list.iter().map(OsString::from))
    }

    #[test]
    fn only_the_settings_option_parses() {
        assert_eq!(args(&[]), Ok(Args::default()));
        let want = Ok(Args {
            settings: Some(PathBuf::from("s")),
        });
        assert_eq!(args(&["--settings", "s"]), want);
        assert_eq!(args(&["--settings=s"]), want);
        for bad in [
            &["--settings"][..],
            &["--settings="],
            &["--settings", "a", "--settings", "b"],
            &["--debug"],
            &["\u{1b}[2J"],
        ] {
            let e = args(bad).unwrap_err();
            assert!(!e.contains('\u{1b}'), "{e}");
        }
    }

    #[test]
    fn a_rejected_command_line_reports_the_reason_and_the_usage() {
        let dir = TempDir::new("resolve");
        let e = resolve("qconvoy-send", ["--debug"].map(OsString::from), dir.path()).unwrap_err();
        assert_eq!(
            e,
            "qconvoy-send: unknown option --debug\nusage: qconvoy-send [--settings <dir>]"
        );
        let s = resolve(
            "qconvoy-send",
            [OsString::from("--settings"), dir.path().into()],
            dir.path(),
        )
        .unwrap();
        assert_eq!(s.dir, dir.path());
    }

    #[test]
    fn shader_caches_move_into_the_settings_directory_unless_per_user() {
        let mut s = Settings {
            mode: Mode::Portable,
            dir: PathBuf::from("p"),
            install_dir: PathBuf::from("p"),
        };
        let none = |_: &str| false;
        let shaders = Path::new("p").join("cache").join("shaders");
        assert_eq!(
            cache_env(&s, none),
            vec![
                ("MESA_SHADER_CACHE_DIR", shaders.clone()),
                ("__GL_SHADER_DISK_CACHE_PATH", shaders),
            ]
        );
        // A variable the operator set stays.
        let mesa = |n: &str| n == "MESA_SHADER_CACHE_DIR";
        assert_eq!(
            cache_env(&s, mesa),
            vec![(
                "__GL_SHADER_DISK_CACHE_PATH",
                Path::new("p").join("cache").join("shaders")
            )]
        );
        s.mode = Mode::Explicit;
        assert_eq!(cache_env(&s, none).len(), 2);
        s.mode = Mode::PerUser;
        assert!(cache_env(&s, none).is_empty());
    }

    #[test]
    fn an_explicit_directory_is_used_and_a_marker_makes_it_portable() {
        let dir = TempDir::new("launch");
        let explicit = settings(
            &Args {
                settings: Some(dir.path().join("s")),
            },
            dir.path(),
        )
        .unwrap();
        assert_eq!(
            (explicit.mode, explicit.dir.clone()),
            (Mode::Explicit, dir.path().join("s"))
        );
        std::fs::write(dir.path().join("portable.txt"), b"").unwrap();
        let portable = settings(&Args::default(), dir.path()).unwrap();
        assert_eq!(portable.mode, Mode::Portable);
        assert!(!install_dir().as_os_str().is_empty());
    }
}
