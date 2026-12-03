// Shared by the build scripts of qconvoy-cli and qconvoy-gui through
// `#[path]`: writes a `.ico` as a compiled resource file (`.res`) that
// link.exe and lld-link take as a linker input.

use std::path::Path;

/// `RT_ICON`: one image of the icon.
const RT_ICON: u16 = 3;
/// `RT_GROUP_ICON`: the directory Explorer reads, naming each image by id.
const RT_GROUP_ICON: u16 = 14;
/// `LANG_ENGLISH`, `SUBLANG_ENGLISH_US`.
const LANGUAGE: u16 = 0x0409;
/// `MOVEABLE | DISCARDABLE`, and `PURE` for the group, as rc.exe writes them.
const ICON_FLAGS: u16 = 0x1010;
const GROUP_FLAGS: u16 = 0x1030;
/// The `ICONDIR` header and each `ICONDIRENTRY` of a `.ico`.
const ICONDIR: usize = 6;
const ICONDIRENTRY: usize = 16;
/// Bounds a `.ico` the build reads: the committed renders are about 120 KB.
const MAX_ICO: u64 = 4 << 20;

/// Writes `ico` to `res` as a resource file holding each image as `RT_ICON`
/// 1 to n and the group as `RT_GROUP_ICON` 1, the id Explorer shows for the
/// file. The output depends on the `.ico` bytes only.
pub fn write(ico: &Path, res: &Path) -> Result<(), String> {
    let size = std::fs::metadata(ico)
        .map_err(|e| format!("cannot read {}: {e}", ico.display()))?
        .len();
    if size > MAX_ICO {
        return Err(format!("{} is over {MAX_ICO} bytes", ico.display()));
    }
    let data = std::fs::read(ico).map_err(|e| format!("cannot read {}: {e}", ico.display()))?;
    let out = compile(&data).map_err(|e| format!("{}: {e}", ico.display()))?;
    std::fs::write(res, out).map_err(|e| format!("cannot write {}: {e}", res.display()))
}

fn compile(ico: &[u8]) -> Result<Vec<u8>, String> {
    if word(ico, 0)? != 0 || word(ico, 2)? != 1 {
        return Err("not an icon file".into());
    }
    let count = word(ico, 4)?;
    if count == 0 {
        return Err("holds no image".into());
    }
    // The empty entry that opens every 32-bit resource file.
    let mut out = Vec::new();
    entry(&mut out, 0, 0, 0, 0, &[]);
    let mut group = Vec::with_capacity(ICONDIR + 14 * usize::from(count));
    group.extend_from_slice(&ico[..ICONDIR]);
    for id in 1..=count {
        let at = ICONDIR + ICONDIRENTRY * usize::from(id - 1);
        let dir = ico
            .get(at..at + ICONDIRENTRY)
            .ok_or("directory truncated")?;
        let len = dword(dir, 8)?;
        let offset = dword(dir, 12)?;
        let image = usize::try_from(offset)
            .ok()
            .zip(usize::try_from(len).ok())
            .and_then(|(o, l)| ico.get(o..o.checked_add(l)?))
            .ok_or_else(|| format!("image {id} lies outside the file"))?;
        entry(&mut out, RT_ICON, id, ICON_FLAGS, LANGUAGE, image);
        // GRPICONDIRENTRY: the ICONDIRENTRY fields up to the size, then the id.
        group.extend_from_slice(&dir[..12]);
        group.extend_from_slice(&id.to_le_bytes());
    }
    entry(&mut out, RT_GROUP_ICON, 1, GROUP_FLAGS, LANGUAGE, &group);
    Ok(out)
}

/// Appends one `RESOURCEHEADER` with an ordinal type and name, then `data`
/// padded to four bytes.
fn entry(out: &mut Vec<u8>, kind: u16, id: u16, flags: u16, language: u16, data: &[u8]) {
    const HEADER: u32 = 32;
    // The images come from a bounded file, so the length fits.
    let len = u32::try_from(data.len()).unwrap_or(u32::MAX);
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(&HEADER.to_le_bytes());
    for ordinal in [kind, id] {
        out.extend_from_slice(&0xFFFFu16.to_le_bytes());
        out.extend_from_slice(&ordinal.to_le_bytes());
    }
    out.extend_from_slice(&0u32.to_le_bytes()); // DataVersion
    out.extend_from_slice(&flags.to_le_bytes());
    out.extend_from_slice(&language.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes()); // Version
    out.extend_from_slice(&0u32.to_le_bytes()); // Characteristics
    out.extend_from_slice(data);
    out.resize(out.len().next_multiple_of(4), 0);
}

fn word(data: &[u8], at: usize) -> Result<u16, String> {
    data.get(at..at + 2)
        .map(|b| u16::from_le_bytes([b[0], b[1]]))
        .ok_or_else(|| "file truncated".into())
}

fn dword(data: &[u8], at: usize) -> Result<u32, String> {
    data.get(at..at + 4)
        .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        .ok_or_else(|| "file truncated".into())
}
