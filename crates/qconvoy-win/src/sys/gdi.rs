//! GDI objects the frontend owns: fonts, brushes, icons and menu bitmaps,
//! each released by its `Drop`; text measurement and the color requests.

use std::ffi::c_void;

use windows::Win32::Foundation::{COLORREF, RECT};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::HiDpi::{GetSystemMetricsForDpi, SystemParametersInfoForDpi};
use windows::Win32::UI::WindowsAndMessaging::*;

use super::window::{Dc, Hwnd};

/// A font.
pub struct Font(HFONT);

impl Font {
    /// The system message font at `dpi`, scaled by `percent`; bold when
    /// `bold`.
    pub fn message(dpi: u32, percent: u16, bold: bool) -> Font {
        let mut m = NONCLIENTMETRICSW {
            cbSize: u32::try_from(std::mem::size_of::<NONCLIENTMETRICSW>()).unwrap_or(0),
            ..Default::default()
        };
        // SAFETY: m is a valid, sized out struct.
        let _ = unsafe {
            SystemParametersInfoForDpi(
                SPI_GETNONCLIENTMETRICS.0,
                m.cbSize,
                Some(std::ptr::from_mut(&mut m).cast::<c_void>()),
                0,
                dpi,
            )
        };
        let mut lf = m.lfMessageFont;
        if lf.lfHeight == 0 {
            lf.lfHeight = -12;
        }
        lf.lfHeight = lf.lfHeight.saturating_mul(i32::from(percent)) / 100;
        if bold {
            lf.lfWeight = FW_BOLD.0 as i32;
        }
        // SAFETY: lf is a valid LOGFONTW.
        Font(unsafe { CreateFontIndirectW(&lf) })
    }

    pub(super) fn raw(&self) -> *mut c_void {
        self.0.0
    }
}

impl Drop for Font {
    fn drop(&mut self) {
        // SAFETY: the font is owned here and no longer selected.
        let _ = unsafe { DeleteObject(self.0.into()) };
    }
}

/// The size of `text` in `font` on `hwnd`'s device context, in pixels.
pub fn measure(hwnd: Hwnd, font: &Font, text: &str) -> (i32, i32) {
    let wide: Vec<u16> = text.encode_utf16().collect();
    let mut size = windows::Win32::Foundation::SIZE::default();
    // SAFETY: the DC is released below; the font outlives the selection.
    unsafe {
        let dc = GetDC(Some(hwnd.raw()));
        let old = SelectObject(dc, font.0.into());
        let _ = GetTextExtentPoint32W(dc, &wide, &mut size);
        SelectObject(dc, old);
        ReleaseDC(Some(hwnd.raw()), dc);
    }
    (size.cx, size.cy)
}

/// The height of `text` in `font` word-wrapped to `width` px, as a static
/// label draws it.
pub fn measure_wrapped(hwnd: Hwnd, font: &Font, text: &str, width: i32) -> i32 {
    let mut wide: Vec<u16> = text.encode_utf16().collect();
    let mut r = RECT {
        right: width.max(1),
        ..Default::default()
    };
    // SAFETY: the DC is released below; the font outlives the selection;
    // DT_CALCRECT only measures, writing the rectangle.
    unsafe {
        let dc = GetDC(Some(hwnd.raw()));
        let old = SelectObject(dc, font.0.into());
        let _ = DrawTextW(
            dc,
            &mut wide,
            &mut r,
            DT_CALCRECT | DT_WORDBREAK | DT_NOPREFIX | DT_EXPANDTABS,
        );
        SelectObject(dc, old);
        ReleaseDC(Some(hwnd.raw()), dc);
    }
    r.bottom.saturating_sub(r.top)
}

/// A window painted with its frame and children by `WM_PRINT` into a
/// memory bitmap, shown or not: width, height and BGRA rows top down.
/// `None` when the window is empty or the bitmap fails.
pub fn print_window(hwnd: Hwnd) -> Option<(i32, i32, Vec<u8>)> {
    let r = hwnd.window_rect();
    if r.w <= 0 || r.h <= 0 {
        return None;
    }
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: u32::try_from(std::mem::size_of::<BITMAPINFOHEADER>()).unwrap_or(0),
            biWidth: r.w,
            biHeight: r.h.saturating_neg(),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let len = usize::try_from(r.w)
        .ok()?
        .checked_mul(usize::try_from(r.h).ok()?)?
        .checked_mul(4)?;
    let mut bits: *mut c_void = std::ptr::null_mut();
    // SAFETY: the DIB section is w by h 32-bit pixels, written by the window
    // during the send and copied out before the DC and bitmap are deleted.
    unsafe {
        let dc = CreateCompatibleDC(None);
        let bitmap = match CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0) {
            Ok(b) if !bits.is_null() => b,
            other => {
                if let Ok(b) = other {
                    let _ = DeleteObject(b.into());
                }
                let _ = DeleteDC(dc);
                return None;
            }
        };
        let old = SelectObject(dc, bitmap.into());
        hwnd.send(
            WM_PRINT,
            dc.0 as usize,
            (PRF_NONCLIENT | PRF_CLIENT | PRF_CHILDREN | PRF_ERASEBKGND) as isize,
        );
        let out = std::slice::from_raw_parts(bits.cast::<u8>(), len).to_vec();
        SelectObject(dc, old);
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(dc);
        Some((r.w, r.h, out))
    }
}

/// A solid brush.
pub struct Brush(HBRUSH);

impl Brush {
    /// A brush of `rgb` (`0x00BBGGRR`).
    pub fn solid(rgb: u32) -> Brush {
        // SAFETY: plain call.
        Brush(unsafe { CreateSolidBrush(COLORREF(rgb)) })
    }

    /// The brush handle as a `WM_CTLCOLOR*` reply.
    pub fn reply(&self) -> isize {
        self.0.0 as isize
    }
}

impl Drop for Brush {
    fn drop(&mut self) {
        // SAFETY: the brush is owned here.
        let _ = unsafe { DeleteObject(self.0.into()) };
    }
}

/// Sets the text and background colors of a `WM_CTLCOLOR*` request.
pub fn set_colors(dc: Dc, text: u32, background: u32) {
    // SAFETY: the DC belongs to the request.
    unsafe {
        SetTextColor(dc.0, COLORREF(text));
        SetBkColor(dc.0, COLORREF(background));
    }
}

/// Fills `hwnd`'s client area with `brush`.
pub fn fill(dc: Dc, hwnd: Hwnd, brush: &Brush) {
    let mut r = RECT::default();
    // SAFETY: r is a valid out pointer; the DC belongs to the request.
    unsafe {
        let _ = GetClientRect(hwnd.raw(), &mut r);
        FillRect(dc.0, &r, brush.0);
    }
}

/// A system color as `0x00BBGGRR`.
pub fn system_color(index: SysColor) -> u32 {
    let i = match index {
        SysColor::Face => COLOR_BTNFACE,
        SysColor::Window => COLOR_WINDOW,
        SysColor::Text => COLOR_WINDOWTEXT,
        SysColor::GrayText => COLOR_GRAYTEXT,
        SysColor::HotLight => COLOR_HOTLIGHT,
    };
    // SAFETY: plain call.
    unsafe { GetSysColor(i) }
}

/// The system colors the frontend reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SysColor {
    /// Dialog background.
    Face,
    /// Field and list background.
    Window,
    /// Window text.
    Text,
    /// Disabled text.
    GrayText,
    /// A link.
    HotLight,
}

/// The height of a 3D border (`SM_CYEDGE`, 2 px at 96 DPI) at `dpi`.
pub fn edge(dpi: u32) -> i32 {
    // SAFETY: plain call.
    unsafe { GetSystemMetricsForDpi(SM_CYEDGE, dpi) }.max(1)
}

/// The width of a vertical scroll bar at `dpi`.
pub fn scroll_width(dpi: u32) -> i32 {
    // SAFETY: plain call.
    unsafe { GetSystemMetricsForDpi(SM_CXVSCROLL, dpi) }.max(1)
}

/// The height of a horizontal scroll bar at `dpi`.
pub fn scroll_height(dpi: u32) -> i32 {
    // SAFETY: plain call.
    unsafe { GetSystemMetricsForDpi(SM_CYHSCROLL, dpi) }.max(1)
}

/// The mean luminance, 0 to 1, of `control`'s vertical scroll bar track
/// (its middle third, inside the border), as `WM_PRINT` paints it; `None`
/// without pixels.
pub fn scroll_bar_luminance(control: Hwnd) -> Option<f64> {
    track_luminance(control, true)
}

/// [`scroll_bar_luminance`] of the horizontal scroll bar.
pub fn hscroll_bar_luminance(control: Hwnd) -> Option<f64> {
    track_luminance(control, false)
}

fn track_luminance(control: Hwnd, vertical: bool) -> Option<f64> {
    let (w, h, bgra) = print_window(control)?;
    let cx = scroll_width(control.dpi());
    let across = |side: i32| {
        (
            side.saturating_sub(cx).saturating_sub(1),
            side.saturating_sub(4),
        )
    };
    let along = |side: i32| (side / 3, side.saturating_mul(2) / 3);
    let ((x0, x1), (y0, y1)) = if vertical {
        (across(w), along(h))
    } else {
        (along(w), across(h))
    };
    let (mut sum, mut n) = (0f64, 0f64);
    for y in y0.max(0)..y1.min(h) {
        for x in x0.max(0)..x1.min(w) {
            let i = usize::try_from(y.saturating_mul(w).saturating_add(x))
                .ok()?
                .saturating_mul(4);
            let p = bgra.get(i..i.saturating_add(3))?;
            sum += (0.0722 * f64::from(p[0]) + 0.7152 * f64::from(p[1]) + 0.2126 * f64::from(p[2]))
                / 255.0;
            n += 1.0;
        }
    }
    (n > 0.0).then(|| sum / n)
}

/// The small icon size (16 px at 96 DPI) at `dpi`.
pub fn small_icon(dpi: u32) -> i32 {
    // SAFETY: plain call.
    unsafe { GetSystemMetricsForDpi(SM_CXSMICON, dpi) }.max(16)
}

/// The large icon size (32 px at 96 DPI) at `dpi`.
pub fn large_icon(dpi: u32) -> i32 {
    // SAFETY: plain call.
    unsafe { GetSystemMetricsForDpi(SM_CXICON, dpi) }.max(32)
}

/// A square premultiplied BGRA image, rows top down.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pixels {
    /// Side in pixels.
    pub side: i32,
    /// `side * side * 4` bytes.
    pub bgra: Vec<u8>,
}

impl Pixels {
    /// A copy with every alpha (and premultiplied color) scaled by
    /// `percent`.
    pub fn faded(&self, percent: u8) -> Pixels {
        Pixels {
            side: self.side,
            bgra: self
                .bgra
                .iter()
                .map(|b| u8::try_from(u16::from(*b) * u16::from(percent) / 100).unwrap_or(0))
                .collect(),
        }
    }

    /// True when any pixel is not fully transparent.
    pub fn visible(&self) -> bool {
        self.bgra
            .chunks(4)
            .any(|p| p.get(3).is_some_and(|a| *a > 0))
    }
}

fn dib(px: &Pixels) -> Option<HBITMAP> {
    dib_wide(px, px.side)
}

/// A DIB `width` px wide holding `px` at its left; the rest is transparent.
fn dib_wide(px: &Pixels, width: i32) -> Option<HBITMAP> {
    let width = width.max(px.side);
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: u32::try_from(std::mem::size_of::<BITMAPINFOHEADER>()).unwrap_or(0),
            biWidth: width,
            biHeight: px.side.saturating_neg(),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let side = usize::try_from(px.side).unwrap_or(0);
    let stride = usize::try_from(width).unwrap_or(0).saturating_mul(4);
    let row = side.saturating_mul(4);
    if px.bgra.len() != row.saturating_mul(side) {
        return None;
    }
    let mut bits: *mut c_void = std::ptr::null_mut();
    // SAFETY: the DIB section is `stride * side` bytes from the header; each
    // copy writes one source row of `row <= stride` bytes inside its row.
    unsafe {
        let bmp = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
        if bits.is_null() {
            let _ = DeleteObject(bmp.into());
            return None;
        }
        let out = bits.cast::<u8>();
        std::ptr::write_bytes(out, 0, stride.saturating_mul(side));
        for (y, src) in px.bgra.chunks_exact(row).enumerate() {
            std::ptr::copy_nonoverlapping(src.as_ptr(), out.add(y.saturating_mul(stride)), row);
        }
        Some(bmp)
    }
}

/// A 32-bit bitmap with alpha, for a menu item.
pub struct Bitmap(HBITMAP);

impl Bitmap {
    /// The bitmap of `px`.
    pub fn new(px: &Pixels) -> Option<Bitmap> {
        dib(px).map(Bitmap)
    }

    pub(super) fn raw(&self) -> HBITMAP {
        self.0
    }
}

impl Drop for Bitmap {
    fn drop(&mut self) {
        // SAFETY: the bitmap is owned here.
        let _ = unsafe { DeleteObject(self.0.into()) };
    }
}

/// An icon.
pub struct Icon(HICON);

impl Icon {
    /// The icon of `px`.
    pub fn new(px: &Pixels) -> Option<Icon> {
        Icon::padded(px, 0)
    }

    /// The icon of `px` with `right` transparent pixels after it, which a
    /// button draws between the icon and its text.
    pub fn padded(px: &Pixels, right: i32) -> Option<Icon> {
        let width = px.side.saturating_add(right.max(0));
        let color = dib_wide(px, width)?;
        // SAFETY: the mask is a monochrome bitmap of the same size; both
        // bitmaps are copied into the icon and deleted after.
        unsafe {
            let mask = CreateBitmap(width, px.side, 1, 1, None);
            let info = ICONINFO {
                fIcon: true.into(),
                hbmMask: mask,
                hbmColor: color,
                ..Default::default()
            };
            let icon = CreateIconIndirect(&info).ok();
            let _ = DeleteObject(mask.into());
            let _ = DeleteObject(color.into());
            icon.map(Icon)
        }
    }

    pub(super) fn raw(&self) -> *mut c_void {
        self.0.0
    }
}

impl Drop for Icon {
    fn drop(&mut self) {
        // SAFETY: the icon is owned here.
        let _ = unsafe { DestroyIcon(self.0) };
    }
}

/// Sets the small and large window icons of `hwnd`; the window keeps the
/// handles while the icons live.
pub fn set_window_icons(hwnd: Hwnd, small: &Icon, large: &Icon) {
    hwnd.send(WM_SETICON, ICON_SMALL as usize, small.raw() as isize);
    hwnd.send(WM_SETICON, ICON_BIG as usize, large.raw() as isize);
}

/// The small and large window icon handles of `hwnd`, 0 where it has none.
pub fn window_icons(hwnd: Hwnd) -> (isize, isize) {
    (
        hwnd.send(WM_GETICON, ICON_SMALL as usize, 0),
        hwnd.send(WM_GETICON, ICON_BIG as usize, 0),
    )
}

/// Gives `to` the window icons of `from`; the handles stay owned by
/// `from`'s icons, which outlive every dialog it owns.
pub fn copy_window_icons(from: Hwnd, to: Hwnd) {
    for kind in [ICON_SMALL, ICON_BIG] {
        let icon = from.send(WM_GETICON, kind as usize, 0);
        to.send(WM_SETICON, kind as usize, icon);
    }
}
