//! The Receive window's controls, their order and their layout.

use qconvoy_app::catalog;
use qconvoy_app::keymap::CommandId;
use qconvoy_app::labels::{self, Control, Part};
use qconvoy_app::receive::{MAX_LOG, ReceiveControl};

use crate::frame::{Frame, FrameController};
use crate::icons::Icon;
use crate::sys::Hwnd;
use crate::sys::controls::{self, Column, Kind};
use crate::sys::{theme, window};

/// Every Receive control.
#[allow(missing_docs, reason = "each field is its control")]
pub struct Widgets {
    pub labels: Vec<(Hwnd, &'static str)>,
    pub bind: Hwnd,
    pub port: Hwnd,
    pub at_startup: Hwnd,
    pub allow: Hwnd,
    /// The error beside `allow`, hidden while there is none.
    pub allow_error: Hwnd,
    pub landing: Hwnd,
    pub browse_landing: Hwnd,
    pub staging: Hwnd,
    pub browse_staging: Hwnd,
    pub staging_reset: Hwnd,
    pub key: Hwnd,
    pub browse_key: Hwnd,
    pub generate_key: Hwnd,
    pub export_key: Hwnd,
    pub heading: Hwnd,
    pub cap: Hwnd,
    pub table: Hwnd,
    pub show_in_folder: Hwnd,
    pub copy_path: Hwnd,
    pub remove: Hwnd,
    pub no_open: Hwnd,
    pub receive: Hwnd,
    pub stop: Hwnd,
}

/// The Received log's context menu.
pub const CONTEXT: [CommandId; 3] = [
    CommandId::ShowInFolder,
    CommandId::CopyPath,
    CommandId::RemoveFromLog,
];

fn name(c: ReceiveControl) -> &'static str {
    labels::label(Control::Receive(c)).name
}

pub(super) fn command_label(id: CommandId) -> &'static str {
    catalog::command(id)
}

impl Widgets {
    /// Builds the controls in `frame`'s window, in reading order.
    pub fn build<C: FrameController>(frame: &Frame<C>) -> Widgets {
        let mut id = 100u16;
        let mut next = || {
            id = id.saturating_add(1);
            id
        };
        let mut labels = Vec::new();
        let mut label = |frame: &Frame<C>, text: &'static str, id: u16| {
            let l = frame.add(Kind::FieldLabel, id, text);
            labels.push((l, text));
            l
        };
        let l_profile = label(frame, name(ReceiveControl::ProfileSwitcher), next());
        let l_bind = label(frame, name(ReceiveControl::BindField), next());
        let bind = frame.add(Kind::Edit, next(), "");
        let l_port = label(frame, catalog::PORT_SEPARATOR, next());
        let port = frame.add(Kind::Edit, next(), "");
        controls::limit(port, 5);
        let at_startup = frame.add(
            Kind::Check,
            next(),
            command_label(CommandId::ReceiveAtStartup),
        );
        let l_allow = label(frame, name(ReceiveControl::AllowField), next());
        let allow = frame.add(Kind::Edit, next(), "");
        let allow_error = frame.add(Kind::Text, next(), "");
        allow_error.show(false);
        let l_landing = label(frame, name(ReceiveControl::LandingField), next());
        let landing = frame.add(Kind::ReadOnly, next(), "");
        let browse_landing = frame.add(Kind::Button, next(), catalog::BROWSE);
        let l_staging = label(frame, name(ReceiveControl::StagingField), next());
        let staging = frame.add(Kind::ReadOnly, next(), "");
        let browse_staging = frame.add(Kind::Button, next(), catalog::BROWSE);
        let staging_reset = frame.add(Kind::IconButton, next(), catalog::STAGING_RESET_HINT);
        let l_key = label(frame, name(ReceiveControl::KeyField), next());
        let key = frame.add(Kind::ReadOnly, next(), "");
        let browse_key = frame.add(Kind::Button, next(), catalog::BROWSE);
        let generate_key = frame.add(Kind::Button, next(), command_label(CommandId::GenerateKey));
        let export_key = frame.add(Kind::Button, next(), command_label(CommandId::ExportKey));
        let l_fp = label(
            frame,
            labels::label(Control::Part(Part::Fingerprint)).name,
            next(),
        );
        let heading = frame.add_heading(next(), catalog::RECEIVED_HEADING);
        let cap = frame.add(Kind::Text, next(), &catalog::received_cap(MAX_LOG));
        let table = frame.add(
            Kind::Table,
            next(),
            labels::label(Control::Part(Part::ReceivedLog)).name,
        );
        let show_in_folder =
            frame.add(Kind::Button, next(), command_label(CommandId::ShowInFolder));
        let copy_path = frame.add(Kind::Button, next(), command_label(CommandId::CopyPath));
        let remove = frame.add(
            Kind::Button,
            next(),
            command_label(CommandId::RemoveFromLog),
        );
        let no_open = frame.add(Kind::Text, next(), catalog::NO_OPEN_HINT);
        let receive = frame.add(Kind::Button, next(), command_label(CommandId::Receive));
        let stop = frame.add(Kind::Button, next(), command_label(CommandId::Stop));
        let w = Widgets {
            labels,
            bind,
            port,
            at_startup,
            allow,
            allow_error,
            landing,
            browse_landing,
            staging,
            browse_staging,
            staging_reset,
            key,
            browse_key,
            generate_key,
            export_key,
            heading,
            cap,
            table,
            show_in_folder,
            copy_path,
            remove,
            no_open,
            receive,
            stop,
        };
        window::order(&[
            l_profile,
            frame.profiles,
            l_bind,
            bind,
            l_port,
            port,
            at_startup,
            l_allow,
            allow,
            allow_error,
            l_landing,
            landing,
            browse_landing,
            l_staging,
            staging,
            staging_reset,
            browse_staging,
            l_key,
            key,
            browse_key,
            l_fp,
            frame.fingerprint,
            generate_key,
            export_key,
            // The heading right before the log names it.
            cap,
            heading,
            table,
            show_in_folder,
            copy_path,
            remove,
            no_open,
            receive,
            stop,
            frame.status,
            frame.warning,
        ]);
        w.set_columns(frame);
        w.set_icons(frame);
        for (c, hwnd) in w.controls(frame) {
            frame.tip(hwnd, Control::Receive(c), Ok(()));
        }
        frame.tips.set(staging_reset, catalog::STAGING_RESET_HINT);
        frame.tip(table, Control::Part(Part::ReceivedLog), Ok(()));
        frame.tips.set(no_open, catalog::NO_OPEN_HINT);
        for (b, c) in [
            (browse_landing, ReceiveControl::BrowseLanding),
            (browse_staging, ReceiveControl::BrowseStaging),
            (browse_key, ReceiveControl::BrowseKey),
        ] {
            theme::set_accessible_name(b, name(c));
        }
        let log = labels::label(Control::Part(Part::ReceivedLog)).name;
        theme::set_accessible_name(table, log);
        // The colon before it is not a name.
        theme::set_accessible_name(port, name(ReceiveControl::PortField));
        controls::set_cue(port, name(ReceiveControl::PortField));
        controls::set_cue(allow, catalog::ALLOW_ANY);
        theme::set_accessible_name(controls::header(table), &catalog::column_headers(log));
        w
    }

    /// Every control with a `ReceiveControl` state.
    pub fn controls<C: FrameController>(&self, frame: &Frame<C>) -> Vec<(ReceiveControl, Hwnd)> {
        vec![
            (ReceiveControl::BindField, self.bind),
            (ReceiveControl::PortField, self.port),
            (ReceiveControl::AllowField, self.allow),
            (ReceiveControl::LandingField, self.landing),
            (ReceiveControl::BrowseLanding, self.browse_landing),
            (ReceiveControl::StagingField, self.staging),
            (ReceiveControl::BrowseStaging, self.browse_staging),
            (ReceiveControl::KeyField, self.key),
            (ReceiveControl::BrowseKey, self.browse_key),
            (ReceiveControl::GenerateKey, self.generate_key),
            (ReceiveControl::ExportKey, self.export_key),
            (ReceiveControl::ReceiveAtStartup, self.at_startup),
            (ReceiveControl::ProfileSwitcher, frame.profiles),
            (ReceiveControl::Receive, self.receive),
            (ReceiveControl::Stop, self.stop),
            (ReceiveControl::ShowInFolder, self.show_in_folder),
            (ReceiveControl::CopyPath, self.copy_path),
            (ReceiveControl::RemoveFromLog, self.remove),
        ]
    }

    /// The buttons with an icon, and the icon.
    pub fn icon_buttons(&self) -> [(Hwnd, Icon); 9] {
        [
            (self.browse_landing, Icon::Open),
            (self.browse_staging, Icon::Open),
            (self.staging_reset, Icon::Clear),
            (self.browse_key, Icon::Open),
            (self.generate_key, Icon::Add),
            (self.export_key, Icon::Save),
            (self.show_in_folder, Icon::Reveal),
            (self.copy_path, Icon::Copy),
            (self.remove, Icon::Remove),
        ]
    }

    /// Sets each button's icon from the frame's current set.
    pub fn set_icons<C: FrameController>(&self, frame: &Frame<C>) {
        let icons = frame.current.icons();
        for (b, icon) in self.icon_buttons() {
            if b == self.staging_reset {
                icons.with_icon_only(icon, |i| controls::set_button_icon(b, i));
            } else {
                icons.with_button(icon, |i| controls::set_button_icon(b, i));
            }
        }
        icons.with_button(Icon::Reload, |i| controls::set_button_icon(self.receive, i));
        icons.with_button(Icon::Stop, |i| controls::set_button_icon(self.stop, i));
    }

    fn set_columns<C: FrameController>(&self, frame: &Frame<C>) {
        let t = frame.ui.borrow().m.text;
        controls::set_columns(
            self.table,
            &[
                Column {
                    title: catalog::COLUMN_TIME,
                    width: t.saturating_mul(9),
                },
                Column {
                    title: catalog::COLUMN_LANDED_AS,
                    width: t.saturating_mul(16),
                },
                Column {
                    title: catalog::COLUMN_SIZE,
                    width: t.saturating_mul(5),
                },
                Column {
                    title: catalog::COLUMN_FROM,
                    width: t.saturating_mul(10),
                },
            ],
        );
    }
}
