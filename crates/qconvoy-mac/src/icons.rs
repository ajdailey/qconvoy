//! Images drawn from the SVGs in `assets/icons/`: the UI icons on menu
//! items and buttons, the connection dot and the program icon.
//!
//! An image is an `NSImage` with a drawing handler, so AppKit draws it again
//! at each scale factor. A UI icon is a template image in black, which
//! AppKit inks for the current appearance and fades while disabled; a theme
//! switch needs no redraw.

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::Bool;
use objc2_app_kit::{NSBezierPath, NSColor, NSImage, NSLineCapStyle, NSLineJoinStyle};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};
use qconvoy_app::keymap::{CommandId, Program};

use crate::svg::{self, Paint, Seg, Svg};

/// One UI icon.
#[allow(missing_docs, reason = "each variant is its SVG")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    About,
    Add,
    Checked,
    Clear,
    Copy,
    Cut,
    Help,
    MoveBottom,
    MoveDown,
    MoveTop,
    MoveUp,
    Open,
    Paste,
    Preferences,
    Quit,
    Reload,
    Remove,
    Reveal,
    Save,
    SelectAll,
    Send,
    Stop,
    Unchecked,
    ZoomIn,
    ZoomOut,
}

fn source(icon: Icon) -> &'static str {
    match icon {
        Icon::About => include_str!("../../../assets/icons/ui/about.svg"),
        Icon::Add => include_str!("../../../assets/icons/ui/add.svg"),
        Icon::Checked => include_str!("../../../assets/icons/ui/checked.svg"),
        Icon::Clear => include_str!("../../../assets/icons/ui/clear.svg"),
        Icon::Copy => include_str!("../../../assets/icons/ui/copy.svg"),
        Icon::Cut => include_str!("../../../assets/icons/ui/cut.svg"),
        Icon::Help => include_str!("../../../assets/icons/ui/help.svg"),
        Icon::MoveBottom => include_str!("../../../assets/icons/ui/move-bottom.svg"),
        Icon::MoveDown => include_str!("../../../assets/icons/ui/move-down.svg"),
        Icon::MoveTop => include_str!("../../../assets/icons/ui/move-top.svg"),
        Icon::MoveUp => include_str!("../../../assets/icons/ui/move-up.svg"),
        Icon::Open => include_str!("../../../assets/icons/ui/open.svg"),
        Icon::Paste => include_str!("../../../assets/icons/ui/paste.svg"),
        Icon::Preferences => include_str!("../../../assets/icons/ui/preferences.svg"),
        Icon::Quit => include_str!("../../../assets/icons/ui/quit.svg"),
        Icon::Reload => include_str!("../../../assets/icons/ui/reload.svg"),
        Icon::Remove => include_str!("../../../assets/icons/ui/remove.svg"),
        Icon::Reveal => include_str!("../../../assets/icons/ui/reveal.svg"),
        Icon::Save => include_str!("../../../assets/icons/ui/save.svg"),
        Icon::SelectAll => include_str!("../../../assets/icons/ui/select-all.svg"),
        Icon::Send => include_str!("../../../assets/icons/ui/send.svg"),
        Icon::Stop => include_str!("../../../assets/icons/ui/stop.svg"),
        Icon::Unchecked => include_str!("../../../assets/icons/ui/unchecked.svg"),
        Icon::ZoomIn => include_str!("../../../assets/icons/ui/zoom-in.svg"),
        Icon::ZoomOut => include_str!("../../../assets/icons/ui/zoom-out.svg"),
    }
}

/// The icon of menu command `id`; a check or radio item shows its state
/// through [`Icon::Checked`] and [`Icon::Unchecked`] instead.
pub fn for_command(id: CommandId) -> Icon {
    use CommandId as C;
    match id {
        C::AddFiles | C::AddFolder | C::QueueText | C::GenerateKey => Icon::Add,
        C::Send => Icon::Send,
        C::Receive | C::TestConnection | C::CheckForUpdates => Icon::Reload,
        C::Cancel | C::Stop => Icon::Stop,
        C::ShowKey | C::EnterKey | C::OpenSettingsFolder | C::OpenLogFolder => Icon::Open,
        C::SaveProfile
        | C::SaveProfileAs
        | C::ExportKey
        | C::ExportProfile
        | C::ExportCliConfig => Icon::Save,
        C::ImportProfile => Icon::Open,
        C::RenameProfile | C::ManageProfiles | C::CommandPalette => Icon::Preferences,
        C::DeleteProfile | C::RemoveSelected | C::RemoveFromLog => Icon::Remove,
        C::DeleteRows => Icon::Clear,
        C::Quit => Icon::Quit,
        C::Cut => Icon::Cut,
        C::Copy | C::CopyDetails | C::CopyPath => Icon::Copy,
        C::Paste => Icon::Paste,
        C::SelectAll => Icon::SelectAll,
        C::MoveUp => Icon::MoveUp,
        C::MoveDown => Icon::MoveDown,
        C::MoveToTop => Icon::MoveTop,
        C::MoveToBottom => Icon::MoveBottom,
        C::ShowInFolder => Icon::Reveal,
        C::ZoomIn => Icon::ZoomIn,
        C::ZoomOut => Icon::ZoomOut,
        C::ZoomReset => Icon::Reload,
        C::UserGuide
        | C::KeyboardShortcuts
        | C::CommandLineOptions
        | C::ShowLog
        | C::ReportIssue => Icon::Help,
        C::About => Icon::About,
        C::ThemeLight | C::ThemeDark | C::ThemeSystem | C::DebugLogFile | C::ReceiveAtStartup => {
            Icon::Unchecked
        }
    }
}

fn color(rgb: u32, alpha: f64) -> Retained<NSColor> {
    let ch = |shift: u32| f64::from((rgb >> shift) & 0xff) / 255.0;
    NSColor::colorWithSRGBRed_green_blue_alpha(ch(16), ch(8), ch(0), alpha)
}

/// Draws `svg` scaled to `side` points, y down, `ink` for `currentColor`.
fn draw(svg: &Svg, side: f64, ink: u32) {
    let k = side / svg.side;
    let p = |q: svg::Point| NSPoint::new(q.x * k, q.y * k);
    for shape in &svg.shapes {
        let path = NSBezierPath::bezierPath();
        for seg in &shape.segs {
            match *seg {
                Seg::Move(a) => path.moveToPoint(p(a)),
                Seg::Line(a) => path.lineToPoint(p(a)),
                Seg::Cubic(a, b, c) => {
                    path.curveToPoint_controlPoint1_controlPoint2(p(c), p(a), p(b))
                }
                Seg::Close => path.closePath(),
            }
        }
        let rgb = |paint: Paint| match paint {
            Paint::Ink => ink,
            Paint::Rgb(c) => c,
        };
        if let Some(fill) = shape.fill {
            color(rgb(fill), 1.0).setFill();
            path.fill();
        }
        if let Some(stroke) = shape.stroke {
            color(rgb(stroke.paint), stroke.opacity).setStroke();
            path.setLineWidth(stroke.width * k);
            path.setLineCapStyle(if stroke.round_cap {
                NSLineCapStyle::Round
            } else {
                NSLineCapStyle::Butt
            });
            path.setLineJoinStyle(if stroke.round_join {
                NSLineJoinStyle::Round
            } else {
                NSLineJoinStyle::Miter
            });
            path.stroke();
        }
    }
}

/// An image of `text` at `side` points; `None` when the SVG does not read.
fn image(text: &str, side: f64, ink: u32) -> Option<Retained<NSImage>> {
    let svg = match svg::parse(text) {
        Ok(s) => s,
        Err(e) => {
            log::warn!("icon not drawn: {e}");
            return None;
        }
    };
    let handler = RcBlock::new(move |_rect: NSRect| -> Bool {
        draw(&svg, side, ink);
        Bool::YES
    });
    Some(NSImage::imageWithSize_flipped_drawingHandler(
        NSSize::new(side, side),
        true,
        &handler,
    ))
}

/// The 16 point template image of `icon`.
pub fn ui(icon: Icon) -> Option<Retained<NSImage>> {
    ui_at(icon, 16.0)
}

/// The template image of `icon` at `side` points.
pub fn ui_at(icon: Icon, side: f64) -> Option<Retained<NSImage>> {
    let img = image(source(icon), side, 0)?;
    img.setTemplate(true);
    Some(img)
}

/// The connection dot in `rgb`, 16 points.
pub fn dot(rgb: u32) -> Option<Retained<NSImage>> {
    image(include_str!("../../../assets/icons/ui/dot.svg"), 16.0, rgb)
}

/// The program icon at `side` points; the light variant for a light
/// appearance.
pub fn app(program: Program, dark: bool, side: f64) -> Option<Retained<NSImage>> {
    let text = match (program, dark) {
        (Program::Send, true) => include_str!("../../../assets/icons/app/qconvoy.svg"),
        (Program::Send, false) => include_str!("../../../assets/icons/app/qconvoy-light.svg"),
        (Program::Receive, true) => include_str!("../../../assets/icons/app/qconvoy-receive.svg"),
        (Program::Receive, false) => {
            include_str!("../../../assets/icons/app/qconvoy-receive-light.svg")
        }
    };
    let img = image(text, side, 0)?;
    img.setAccessibilityDescription(Some(&NSString::from_str("")));
    Some(img)
}
