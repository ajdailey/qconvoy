//! Another `qconvoy.exe` for the registered service: its command in the service
//! control manager and its firewall rule.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use super::saved::Saved;
use super::windows::{plain, registered_image, rule_exists, rule_of_program, rule_program};
use super::windows_image::{Moved, program, with_program};
use super::windows_scm::set_command;
use super::{Program, Update};

/// The mark holding the service's old command and its new program.
const PROGRAM: &str = "program";

/// True when `registered` is the `qconvoy.exe` of the folder `dir`, which can be
/// gone.
pub(super) fn is_in(registered: &str, dir: &Path) -> bool {
    let exe = dir.join("qconvoy.exe");
    let same = |path: &Path| registered.eq_ignore_ascii_case(&plain(path));
    same(&exe) || fs::canonicalize(&exe).is_ok_and(|exe| same(&exe))
}

/// The change from `old` to `exe`, which is in place.
pub(super) fn update(old: String, exe: &Path) -> Update {
    Update {
        program: Some(Program {
            old: old.into(),
            old_version: None,
            new: PathBuf::from(plain(exe)),
            content: None,
        }),
        files: Vec::new(),
    }
}

/// Points the service and its firewall rule at `new`. The command keeps its
/// arguments, and the rule every limit. Without a rule for the old program, none
/// changes.
pub(super) fn apply(saved: &Saved, new: &Path) -> io::Result<()> {
    let image = registered_image()?;
    let new = new.display().to_string();
    let odd = || io::Error::other(format!("the service has the unknown command {image}"));
    let moved = Moved::new(&image, &new).ok_or_else(odd)?;
    let command = with_program(&image, &new).ok_or_else(odd)?;
    saved.mark(PROGRAM, &moved.to_text())?;
    set_command(&command)?;
    repoint(&moved.old, &moved.new)
}

fn repoint(from: &str, to: &str) -> io::Result<()> {
    // Without the firewall service there is no rule to change.
    if rule_exists() && rule_of_program(from)? {
        rule_program(from, to)?;
    }
    Ok(())
}

/// What [`apply`] recorded in `saved`; an error for a damaged record.
pub(super) fn recorded(saved: &Saved) -> io::Result<Option<Moved>> {
    let Some(text) = saved.read(PROGRAM)? else {
        return Ok(None);
    };
    let moved = Moved::parse(&text).ok_or_else(|| saved.damaged(PROGRAM))?;
    Ok(Some(moved))
}

/// Undoes [`apply`], whatever it reached. When the old program is gone, the
/// service keeps the one it has: setup has removed the old folder since then.
pub(super) fn undo(moved: &Moved) -> io::Result<()> {
    if !Path::new(&moved.old).is_file() {
        return Ok(());
    }
    repoint(&moved.new, &moved.old)?;
    // `remove` of an older `qconvoy` deletes the service.
    match registered_image() {
        Ok(now) if program(&now) == Some(moved.new.as_str()) => set_command(&moved.image),
        Ok(_) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}
