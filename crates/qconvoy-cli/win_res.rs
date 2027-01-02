// Shared by the build scripts of qconvoy-cli and qconvoy-gui through
// `#[path]`: writes a program's icon and version information as a compiled
// resource file (`.res`) that link.exe and lld-link take as a linker input.

use std::path::Path;

/// `RT_ICON`: one image of the icon.
const RT_ICON: u16 = 3;
/// `RT_GROUP_ICON`: the directory Explorer reads, naming each image by id.
const RT_GROUP_ICON: u16 = 14;
/// `RT_VERSION`: the version information File Properties > Details shows.
const RT_VERSION: u16 = 16;
/// `LANG_ENGLISH`, `SUBLANG_ENGLISH_US`.
const LANGUAGE: u16 = 0x0409;
/// `MOVEABLE | DISCARDABLE`, and `PURE` for the group, as rc.exe writes them.
const ICON_FLAGS: u16 = 0x1010;
const GROUP_FLAGS: u16 = 0x1030;
/// `MOVEABLE | PURE`, as rc.exe writes a version resource.
const VERSION_FLAGS: u16 = 0x0030;
/// The `ICONDIR` header and each `ICONDIRENTRY` of a `.ico`.
const ICONDIR: usize = 6;
const ICONDIRENTRY: usize = 16;
/// Bounds a `.ico` the build reads: the committed renders are about 120 KB.
const MAX_ICO: u64 = 4 << 20;

/// The version information of one program.
pub struct Version<'a> {
    /// `FileVersion` and `ProductVersion`: [`build_version`].
    pub version: &'a str,
    /// `FileDescription`, the program name Windows shows for the file.
    pub description: &'a str,
    /// `OriginalFilename`, such as `qconvoy-send.exe`.
    pub file: &'a str,
}

/// The version that `--version` and About show and the setup carries, such as
/// `0.1.1+1a2b3c4`: `QCONVOY_BUILD_VERSION`, which `scripts/build.sh` sets, else
/// the crate version.
pub fn build_version() -> String {
    println!("cargo::rerun-if-env-changed=QCONVOY_BUILD_VERSION");
    std::env::var("QCONVOY_BUILD_VERSION").unwrap_or_else(|_| env!("CARGO_PKG_VERSION").into())
}

/// Writes `res` as a resource file holding each image of `ico` as `RT_ICON`
/// 1 to n, the group as `RT_GROUP_ICON` 1, the id Explorer shows for the
/// file, and `version` as `RT_VERSION` 1. The output depends on the
/// arguments only.
pub fn write(ico: &Path, version: &Version, res: &Path) -> Result<(), String> {
    let size = std::fs::metadata(ico)
        .map_err(|e| format!("cannot read {}: {e}", ico.display()))?
        .len();
    if size > MAX_ICO {
        return Err(format!("{} is over {MAX_ICO} bytes", ico.display()));
    }
    let data = std::fs::read(ico).map_err(|e| format!("cannot read {}: {e}", ico.display()))?;
    let mut out = compile(&data).map_err(|e| format!("{}: {e}", ico.display()))?;
    let info = version_info(version)?;
    entry(&mut out, RT_VERSION, 1, VERSION_FLAGS, LANGUAGE, &info);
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

/// The `VS_VERSIONINFO` block: the fixed file information with the version
/// as `major.minor.patch.0`, then US English, Unicode strings.
fn version_info(v: &Version) -> Result<Vec<u8>, String> {
    // A pre-release or build suffix has no place in the four numbers.
    let core = v.version.split(['-', '+']).next().unwrap_or_default();
    let numbers: Vec<u16> = core
        .split('.')
        .map(|n| {
            n.parse()
                .map_err(|_| format!("version {} is not numeric", v.version))
        })
        .collect::<Result<_, _>>()?;
    let [major, minor, patch] = numbers[..] else {
        return Err(format!("version {} is not major.minor.patch", v.version));
    };
    let ms = u32::from(major) << 16 | u32::from(minor);
    let ls = u32::from(patch) << 16;
    // VS_FIXEDFILEINFO: signature, structure version 1.0, file and product
    // version, flags mask 0x3F, no flags, VOS_NT_WINDOWS32, VFT_APP, no
    // subtype, no date.
    let fixed: Vec<u8> = [
        0xFEEF_04BD,
        0x0001_0000,
        ms,
        ls,
        ms,
        ls,
        0x3F,
        0,
        0x0004_0004,
        1,
        0,
        0,
        0,
    ]
    .iter()
    .flat_map(|d: &u32| d.to_le_bytes())
    .collect();
    let mut strings = Vec::new();
    for (key, value) in [
        ("CompanyName", "QConvoy"),
        ("FileDescription", v.description),
        ("FileVersion", v.version),
        ("LegalCopyright", "Copyright 2026 Adam Dailey"),
        ("OriginalFilename", v.file),
        ("ProductName", "QConvoy"),
        ("ProductVersion", v.version),
    ] {
        let text = utf16z(value);
        // wValueLength of a String counts WCHARs, the terminator included.
        let chars = u16::try_from(text.len() / 2).map_err(|_| format!("{key} is too long"))?;
        strings.push(node(key, 1, &text, chars, &[])?);
    }
    let table = node("040904b0", 1, &[], 0, &strings)?;
    let string_info = node("StringFileInfo", 1, &[], 0, &[table])?;
    // Translation: language 0x0409, code page 1200 (UTF-16LE).
    let var = node("Translation", 0, &0x04B0_0409u32.to_le_bytes(), 4, &[])?;
    let var_info = node("VarFileInfo", 1, &[], 0, &[var])?;
    node("VS_VERSION_INFO", 0, &fixed, 52, &[string_info, var_info])
}

/// One version-information block: `wLength`, `wValueLength`, `wType` (1
/// text, 0 binary), the key, the value and the children, each starting on a
/// four-byte boundary. `wLength` leaves out the block's own trailing padding.
fn node(
    key: &str,
    kind: u16,
    value: &[u8],
    value_len: u16,
    children: &[Vec<u8>],
) -> Result<Vec<u8>, String> {
    let mut out = vec![0; 6];
    out.extend(utf16z(key));
    out.resize(out.len().next_multiple_of(4), 0);
    out.extend_from_slice(value);
    for child in children {
        out.resize(out.len().next_multiple_of(4), 0);
        out.extend_from_slice(child);
    }
    let len = u16::try_from(out.len()).map_err(|_| format!("{key} block is over 64 KB"))?;
    out[0..2].copy_from_slice(&len.to_le_bytes());
    out[2..4].copy_from_slice(&value_len.to_le_bytes());
    out[4..6].copy_from_slice(&kind.to_le_bytes());
    Ok(out)
}

/// `text` as null-terminated UTF-16LE.
fn utf16z(text: &str) -> Vec<u8> {
    text.encode_utf16()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect()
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
