//! The one keymap table: menu placement and keys of every command. Menu
//! accelerators, Help > Keyboard Shortcuts and the command palette read it.
//!
//! Every command has keys except Check for Updates. A [`Scope::Table`] key
//! acts only while the Send table or the Received log has focus, so Delete
//! and Shift+Delete keep their text-field meaning elsewhere. Labels come
//! from [`crate::catalog`], with `&` before the mnemonic letter.

use crate::catalog;

/// The two GUI programs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Program {
    /// `qconvoy-send`.
    Send,
    /// `qconvoy-receive`.
    Receive,
}

/// A menu-bar menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Menu {
    /// File.
    File,
    /// Edit.
    Edit,
    /// View.
    View,
    /// View > Theme.
    Theme,
    /// Help.
    Help,
}

/// Every command of either program.
#[allow(missing_docs, reason = "each variant is its menu label")]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CommandId {
    AddFiles,
    AddFolder,
    QueueText,
    Send,
    TestConnection,
    Cancel,
    ShowKey,
    EnterKey,
    Receive,
    Stop,
    GenerateKey,
    ExportKey,
    ReceiveAtStartup,
    SaveProfile,
    SaveProfileAs,
    RenameProfile,
    DeleteProfile,
    ManageProfiles,
    ImportProfile,
    ExportProfile,
    ExportCliConfig,
    Quit,
    Cut,
    Copy,
    Paste,
    SelectAll,
    RemoveSelected,
    DeleteRows,
    MoveUp,
    MoveDown,
    MoveToTop,
    MoveToBottom,
    CopyDetails,
    ShowInFolder,
    CopyPath,
    RemoveFromLog,
    ThemeLight,
    ThemeDark,
    ThemeSystem,
    ZoomIn,
    ZoomOut,
    ZoomReset,
    CommandPalette,
    UserGuide,
    KeyboardShortcuts,
    CommandLineOptions,
    ShowLog,
    DebugLogFile,
    OpenLogFolder,
    OpenSettingsFolder,
    ReportIssue,
    CheckForUpdates,
    About,
}

/// A key without modifiers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    /// A printable ASCII character, letters lowercase.
    Char(char),
    /// F1 to F12.
    F(u8),
    /// Up arrow.
    Up,
    /// Down arrow.
    Down,
    /// Home.
    Home,
    /// End.
    End,
    /// Delete.
    Delete,
    /// Enter or Return.
    Enter,
}

/// A key and its modifiers. `primary` is Ctrl, or Cmd on macOS; `alt` is
/// Alt, or Option on macOS.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Keys {
    /// Ctrl or Cmd.
    pub primary: bool,
    /// Shift.
    pub shift: bool,
    /// Alt or Option.
    pub alt: bool,
    /// The key.
    pub key: Key,
}

/// Where a key acts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    /// Anywhere in the main window.
    Window,
    /// While the Send table or the Received log has focus.
    Table,
}

/// How a platform writes keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyForm {
    /// `Ctrl+Alt+Shift+P`.
    Windows,
    /// GTK's order, `Shift+Ctrl+Alt+P`.
    Gtk,
    /// `Cmd+Option+Shift+P`.
    Mac,
}

impl Keys {
    /// The keys as `form` writes them.
    pub fn text(&self, form: KeyForm) -> String {
        let (primary, alt) = match form {
            KeyForm::Mac => ("Cmd+", "Option+"),
            KeyForm::Windows | KeyForm::Gtk => ("Ctrl+", "Alt+"),
        };
        let mut out = String::new();
        if form == KeyForm::Gtk && self.shift {
            out.push_str("Shift+");
        }
        if self.primary {
            out.push_str(primary);
        }
        if self.alt {
            out.push_str(alt);
        }
        if form != KeyForm::Gtk && self.shift {
            out.push_str("Shift+");
        }
        match self.key {
            Key::Char(c) => out.push(c.to_ascii_uppercase()),
            Key::F(n) => out.push_str(&format!("F{n}")),
            Key::Up => out.push_str("Up"),
            Key::Down => out.push_str("Down"),
            Key::Home => out.push_str("Home"),
            Key::End => out.push_str("End"),
            Key::Delete => out.push_str("Delete"),
            Key::Enter => out.push_str("Enter"),
        }
        out
    }
}

/// How a menu item shows its state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Item {
    /// A plain command.
    Plain,
    /// A check item.
    Check,
    /// One of a radio group.
    Radio,
}

/// One row of the table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Command {
    /// The command.
    pub id: CommandId,
    /// Its menu.
    pub menu: Menu,
    /// Separator group inside the menu; a new number starts a group.
    pub group: u8,
    /// Its keys; `None` only for Check for Updates.
    pub keys: Option<Keys>,
    /// Where the keys act.
    pub scope: Scope,
    /// Plain, check or radio.
    pub item: Item,
}

impl Command {
    /// The keys on a platform: macOS adds Cmd to the Option moves, since
    /// Option+arrow moves by word in a table cell editor there.
    pub fn keys_for(&self, form: KeyForm) -> Option<Keys> {
        let moves = matches!(
            self.id,
            CommandId::MoveUp
                | CommandId::MoveDown
                | CommandId::MoveToTop
                | CommandId::MoveToBottom
        );
        self.keys.map(|keys| Keys {
            primary: keys.primary || (form == KeyForm::Mac && moves),
            ..keys
        })
    }

    /// The menu label, with its mnemonic.
    pub fn label(&self) -> &'static str {
        catalog::command(self.id)
    }
}

const fn k(primary: bool, shift: bool, alt: bool, key: Key) -> Option<Keys> {
    Some(Keys {
        primary,
        shift,
        alt,
        key,
    })
}

const fn p(c: char) -> Option<Keys> {
    k(true, false, false, Key::Char(c))
}

const fn ps(c: char) -> Option<Keys> {
    k(true, true, false, Key::Char(c))
}

const fn cmd(id: CommandId, menu: Menu, group: u8, keys: Option<Keys>) -> Command {
    Command {
        id,
        menu,
        group,
        keys,
        scope: Scope::Window,
        item: Item::Plain,
    }
}

const fn table(id: CommandId, group: u8, keys: Option<Keys>) -> Command {
    Command {
        id,
        menu: Menu::Edit,
        group,
        keys,
        scope: Scope::Table,
        item: Item::Plain,
    }
}

const fn with(c: Command, item: Item) -> Command {
    Command {
        id: c.id,
        menu: c.menu,
        group: c.group,
        keys: c.keys,
        scope: c.scope,
        item,
    }
}

use CommandId as C;
use Menu::{Edit, File, Help, Theme, View};

const SEND_FILE: [Command; 8] = [
    cmd(C::AddFiles, File, 0, p('o')),
    cmd(C::AddFolder, File, 0, ps('o')),
    cmd(C::QueueText, File, 0, p('t')),
    cmd(C::Send, File, 1, k(true, false, false, Key::Enter)),
    cmd(C::TestConnection, File, 1, ps('t')),
    cmd(C::Cancel, File, 1, p('.')),
    cmd(C::ShowKey, File, 2, p('k')),
    cmd(C::EnterKey, File, 2, ps('k')),
];

const RECEIVE_FILE: [Command; 5] = [
    cmd(C::Receive, File, 0, p('r')),
    cmd(C::Stop, File, 0, p('.')),
    cmd(C::GenerateKey, File, 1, p('g')),
    cmd(C::ExportKey, File, 1, ps('g')),
    with(cmd(C::ReceiveAtStartup, File, 1, ps('r')), Item::Check),
];

const PROFILE_FILE: [Command; 7] = [
    cmd(C::SaveProfile, File, 3, p('s')),
    cmd(C::SaveProfileAs, File, 3, ps('s')),
    cmd(C::RenameProfile, File, 3, k(false, false, false, Key::F(2))),
    cmd(C::DeleteProfile, File, 3, ps('d')),
    cmd(C::ManageProfiles, File, 3, ps('m')),
    cmd(C::ImportProfile, File, 4, p('i')),
    cmd(C::ExportProfile, File, 4, ps('e')),
];

const SEND_EXPORT: [Command; 1] = [cmd(C::ExportCliConfig, File, 4, p('e'))];

const QUIT: [Command; 1] = [cmd(C::Quit, File, 5, p('q'))];

const CLIPBOARD: [Command; 4] = [
    cmd(C::Cut, Edit, 0, p('x')),
    cmd(C::Copy, Edit, 0, p('c')),
    cmd(C::Paste, Edit, 0, p('v')),
    cmd(C::SelectAll, Edit, 0, p('a')),
];

const SEND_EDIT: [Command; 8] = [
    table(C::RemoveSelected, 1, k(false, false, false, Key::Delete)),
    table(C::DeleteRows, 1, k(false, true, false, Key::Delete)),
    table(C::MoveUp, 2, k(false, false, true, Key::Up)),
    table(C::MoveDown, 2, k(false, false, true, Key::Down)),
    table(C::MoveToTop, 2, k(false, false, true, Key::Home)),
    table(C::MoveToBottom, 2, k(false, false, true, Key::End)),
    cmd(C::CopyDetails, Edit, 3, ps('c')),
    cmd(C::ShowInFolder, Edit, 3, ps('f')),
];

const RECEIVE_EDIT: [Command; 3] = [
    cmd(C::ShowInFolder, Edit, 1, ps('f')),
    cmd(C::CopyPath, Edit, 1, ps('c')),
    table(C::RemoveFromLog, 1, k(false, false, false, Key::Delete)),
];

const VIEW: [Command; 7] = [
    with(cmd(C::ThemeLight, Theme, 0, ps('1')), Item::Radio),
    with(cmd(C::ThemeDark, Theme, 0, ps('2')), Item::Radio),
    with(cmd(C::ThemeSystem, Theme, 0, ps('3')), Item::Radio),
    cmd(C::ZoomIn, View, 1, p('=')),
    cmd(C::ZoomOut, View, 1, p('-')),
    cmd(C::ZoomReset, View, 1, p('0')),
    cmd(C::CommandPalette, View, 2, ps('p')),
];

const HELP: [Command; 10] = [
    cmd(C::UserGuide, Help, 0, k(false, false, false, Key::F(1))),
    cmd(C::KeyboardShortcuts, Help, 0, p('/')),
    cmd(
        C::CommandLineOptions,
        Help,
        0,
        k(true, false, false, Key::F(1)),
    ),
    cmd(C::ShowLog, Help, 1, p('l')),
    with(cmd(C::DebugLogFile, Help, 1, ps('l')), Item::Check),
    cmd(C::OpenLogFolder, Help, 1, p('j')),
    cmd(C::OpenSettingsFolder, Help, 1, ps('j')),
    cmd(C::ReportIssue, Help, 2, ps('b')),
    cmd(C::CheckForUpdates, Help, 2, None),
    cmd(C::About, Help, 3, k(false, true, false, Key::F(1))),
];

/// Every command of `program`, in menu order.
pub fn commands(program: Program) -> Vec<Command> {
    let (file, export, edit): (&[Command], &[Command], &[Command]) = match program {
        Program::Send => (&SEND_FILE, &SEND_EXPORT, &SEND_EDIT),
        Program::Receive => (&RECEIVE_FILE, &[], &RECEIVE_EDIT),
    };
    [
        file,
        &PROFILE_FILE,
        export,
        &QUIT,
        &CLIPBOARD,
        edit,
        &VIEW,
        &HELP,
    ]
    .concat()
}

/// The command `id` of `program`.
pub fn command(program: Program, id: CommandId) -> Option<Command> {
    commands(program).into_iter().find(|c| c.id == id)
}

/// The menu label of `menu`, with its mnemonic.
pub fn menu_label(menu: Menu) -> &'static str {
    catalog::menu(menu)
}

/// `label` without its mnemonic marker: `&&` is a literal `&`.
pub fn display(label: &str) -> String {
    let mut out = String::with_capacity(label.len());
    let mut chars = label.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '&' {
            if chars.peek() == Some(&'&') {
                out.push('&');
                chars.next();
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// The mnemonic letter of `label`, lowercase.
pub fn mnemonic(label: &str) -> Option<char> {
    let mut chars = label.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '&' {
            match chars.next() {
                Some('&') => {}
                Some(m) => return Some(m.to_ascii_lowercase()),
                None => return None,
            }
        }
    }
    None
}

#[cfg(test)]
mod tests;
