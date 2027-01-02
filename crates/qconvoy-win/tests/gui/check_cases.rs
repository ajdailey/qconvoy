//! Win32 cases of the check boxes under Dark, in the Receive window and the
//! update dialog of both programs, read from pixels: the text's contrast, and
//! its place beside that under Light.

use std::rc::Rc;

use qconvoy_app::ZOOM;
use qconvoy_app::keymap::CommandId;
use qconvoy_app::prefs::{Channel, Theme};
use qconvoy_app::view::UpdateAsk;
use qconvoy_win::frame::{Frame, FrameController};
use qconvoy_win::sys::{Hwnd, buttons, dark};

use super::allow_cases::{contrast, most_common};
use super::harness::*;

pub const CASES: [(&str, fn()); 3] = [
    (
        "check_box_text_reads_at_4_5_to_1_in_both_themes",
        check_box_text_reads_at_4_5_to_1_in_both_themes,
    ),
    (
        "check_box_text_keeps_its_place_under_dark",
        check_box_text_keeps_its_place_under_dark,
    ),
    (
        "a_contrast_theme_keeps_windows_check_box_text",
        a_contrast_theme_keeps_windows_check_box_text,
    ),
];

/// The text of a check box under Dark, enabled and disabled: the program's own
/// colors, since the color Windows draws it in depends on the Windows build.
const DARK_TEXT: u32 = 0x00e6_e6e6;
const DARK_DISABLED: u32 = 0x0080_8080;

/// The pixels of a check box from its text on, row by row.
struct Drawn {
    width: usize,
    pixels: Vec<u32>,
    background: u32,
    /// The columns of the whole check box before the pixels: the box.
    left: usize,
}

/// The first and the last column and row.
type Place = [usize; 4];

impl Drawn {
    /// What follows the first empty columns after the box.
    fn read(check: Hwnd) -> Drawn {
        let (width, pixels) = dark::client_pixels(check).expect("the check box draws");
        let background = most_common(&pixels);
        let inked = |x: usize| {
            pixels
                .iter()
                .skip(x)
                .step_by(width)
                .any(|p| *p != background)
        };
        let glyph = (0..width).find(|x| inked(*x)).expect("the box draws");
        let gap = (glyph..width).find(|x| !inked(*x)).expect("a gap");
        Drawn::read_from(check, gap)
    }

    /// What starts at column `left`. The focus rectangle can touch the box.
    fn read_from(check: Hwnd, left: usize) -> Drawn {
        let (width, pixels) = dark::client_pixels(check).expect("the check box draws");
        Drawn {
            width: width - left,
            background: most_common(&pixels),
            pixels: pixels
                .chunks(width)
                .flat_map(|row| &row[left..])
                .copied()
                .collect(),
            left,
        }
    }

    /// The place of the pixels that `ink` names by index.
    fn place(&self, ink: impl Fn(usize) -> bool) -> Place {
        let mut place = [usize::MAX, 0, usize::MAX, 0];
        for i in (0..self.pixels.len()).filter(|i| ink(*i)) {
            let (x, y) = (self.left + i % self.width, i / self.width);
            place = [
                place[0].min(x),
                place[1].max(x),
                place[2].min(y),
                place[3].max(y),
            ];
        }
        assert!(place[0] <= place[1], "the pixels hold ink");
        place
    }

    /// The place of the text and of the focus rectangle around it.
    fn ink(&self) -> Place {
        self.place(|i| self.pixels[i] != self.background)
    }

    /// The place of what differs from `other`.
    fn change(&self, other: &Drawn) -> Place {
        self.place(|i| self.pixels[i] != other.pixels[i])
    }

    /// The color of the strongest pixel and its contrast.
    fn text(&self) -> (u32, f64) {
        self.pixels
            .iter()
            .map(|p| (*p, contrast(*p, self.background)))
            .fold((self.background, 1.0), |a, b| if b.1 > a.1 { b } else { a })
    }
}

/// Opens the update dialog of `frame` and returns it with its check box.
pub fn update_dialog<C: FrameController>(frame: &Rc<Frame<C>>) -> (Hwnd, Hwnd) {
    let ask = UpdateAsk {
        found: Err("held by the test".into()),
        managed: None,
        at_startup: false,
        channel: Channel::Stable,
    };
    qconvoy_win::about::update(frame, &ask, Box::new(|_| {}));
    let dialog = frame.update_dialog.get();
    let check = dialog
        .children()
        .into_iter()
        .find(|c| c.text() == qconvoy_app::catalog::CHECK_AT_STARTUP)
        .expect("the update dialog's check box");
    (dialog, check)
}

fn check_box_text_reads_at_4_5_to_1_in_both_themes() {
    for start in [Theme::Light, Theme::Dark] {
        let r = fixture_with("checks", start);
        let s = send_fixture_with("checks", start);
        let (receive_update, receive_check) = update_dialog(&r.app.frame);
        let (send_update, send_check) = update_dialog(&s.app.frame);
        let checks = [
            (r.app.w.at_startup, "Receive at Startup"),
            (receive_check, "Receive's update dialog"),
            (send_check, "Send's update dialog"),
        ];
        let mut wrong = Vec::new();
        let mut read = |at: &str, dark: bool| {
            for (check, name) in checks {
                let (on, ratio) = Drawn::read(check).text();
                check.enable(false);
                let (off, dim) = Drawn::read(check).text();
                check.enable(true);
                let line = format!(
                    "{name}, {at}: {on:06x} at {ratio:.2}:1, disabled {off:06x} at {dim:.2}:1"
                );
                println!("  {line}");
                if ratio < 4.5 || dim >= ratio || (dark && (on, off) != (DARK_TEXT, DARK_DISABLED))
                {
                    wrong.push(line);
                }
            }
        };
        drain(&r.app.frame);
        drain(&s.app.frame);
        read(&format!("{start:?} start"), start == Theme::Dark);
        for id in [
            CommandId::ThemeDark,
            CommandId::ThemeLight,
            CommandId::ThemeDark,
        ] {
            r.app.run_command(id);
            s.app.run_command(id);
            drain(&r.app.frame);
            drain(&s.app.frame);
            read(
                &format!("{start:?} start, {id:?}"),
                id == CommandId::ThemeDark,
            );
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
        receive_update.close();
        send_update.close();
    }
}

/// Columns or rows that an edge of the text may move between the themes: the
/// antialiasing of a light text on dark and of a dark text on light differs.
const SHIFT: usize = 1;

/// The text, the mnemonic underline, which draws with the keyboard cues, and the
/// focus rectangle, each where Light has it.
fn check_box_text_keeps_its_place_under_dark() {
    let f = fixture_with("check-place", Theme::Light);
    let frame = &f.app.frame;
    let (check, landing) = (f.app.w.at_startup, f.app.w.landing);
    let read = |id: CommandId| {
        f.app.run_command(id);
        drain(frame);
        landing.focus();
        buttons::show_keyboard_cues(check, false);
        let plain = Drawn::read(check);
        buttons::show_keyboard_cues(check, true);
        let cues = Drawn::read_from(check, plain.left);
        check.focus();
        let focus = Drawn::read_from(check, plain.left);
        [plain.ink(), cues.change(&plain), focus.change(&cues)]
    };
    let mut moved = Vec::new();
    for zoom in ZOOM {
        frame.set_zoom(zoom);
        drain(frame);
        let light = read(CommandId::ThemeLight);
        let dark = read(CommandId::ThemeDark);
        let line = format!("{zoom} %: text, underline, focus: Light {light:?}, Dark {dark:?}");
        println!("  {line}");
        let pairs = light.as_flattened().iter().zip(dark.as_flattened());
        if pairs.into_iter().any(|(l, d)| l.abs_diff(*d) > SHIFT) {
            moved.push(line);
        }
    }
    assert!(moved.is_empty(), "{moved:#?}");
}

fn a_contrast_theme_keeps_windows_check_box_text() {
    let f = fixture_with("check-contrast", Theme::Dark);
    let check = f.app.w.at_startup;
    drain(&f.app.frame);
    let (ours, _) = Drawn::read(check).text();
    qconvoy_win::theme::simulate_contrast(Some(true));
    let (windows, _) = Drawn::read(check).text();
    qconvoy_win::theme::simulate_contrast(None);
    println!("  Dark {ours:06x}, contrast theme {windows:06x}");
    assert_eq!(ours, DARK_TEXT);
    assert_ne!(windows, DARK_TEXT, "the text under a contrast theme");
}
