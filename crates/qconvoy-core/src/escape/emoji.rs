//! The characters that U+FE0F directly after them turns into an emoji.

/// The bases of the emoji presentation sequences in
/// <https://www.unicode.org/Public/17.0.0/ucd/emoji/emoji-variation-sequences.txt>
/// in ascending order, without the digits, `#` and `*`: U+FE0F after one of those
/// shows nothing.
const BASES: [u32; 359] = [
    0xa9, 0xae, 0x203c, 0x2049, 0x2122, 0x2139, 0x2194, 0x2195, 0x2196, 0x2197, 0x2198, 0x2199,
    0x21a9, 0x21aa, 0x231a, 0x231b, 0x2328, 0x23cf, 0x23e9, 0x23ea, 0x23eb, 0x23ec, 0x23ed, 0x23ee,
    0x23ef, 0x23f0, 0x23f1, 0x23f2, 0x23f3, 0x23f8, 0x23f9, 0x23fa, 0x24c2, 0x25aa, 0x25ab, 0x25b6,
    0x25c0, 0x25fb, 0x25fc, 0x25fd, 0x25fe, 0x2600, 0x2601, 0x2602, 0x2603, 0x2604, 0x260e, 0x2611,
    0x2614, 0x2615, 0x2618, 0x261d, 0x2620, 0x2622, 0x2623, 0x2626, 0x262a, 0x262e, 0x262f, 0x2638,
    0x2639, 0x263a, 0x2640, 0x2642, 0x2648, 0x2649, 0x264a, 0x264b, 0x264c, 0x264d, 0x264e, 0x264f,
    0x2650, 0x2651, 0x2652, 0x2653, 0x265f, 0x2660, 0x2663, 0x2665, 0x2666, 0x2668, 0x267b, 0x267e,
    0x267f, 0x2692, 0x2693, 0x2694, 0x2695, 0x2696, 0x2697, 0x2699, 0x269b, 0x269c, 0x26a0, 0x26a1,
    0x26a7, 0x26aa, 0x26ab, 0x26b0, 0x26b1, 0x26bd, 0x26be, 0x26c4, 0x26c5, 0x26c8, 0x26ce, 0x26cf,
    0x26d1, 0x26d3, 0x26d4, 0x26e9, 0x26ea, 0x26f0, 0x26f1, 0x26f2, 0x26f3, 0x26f4, 0x26f5, 0x26f7,
    0x26f8, 0x26f9, 0x26fa, 0x26fd, 0x2702, 0x2705, 0x2708, 0x2709, 0x270a, 0x270b, 0x270c, 0x270d,
    0x270f, 0x2712, 0x2714, 0x2716, 0x271d, 0x2721, 0x2728, 0x2733, 0x2734, 0x2744, 0x2747, 0x274c,
    0x274e, 0x2753, 0x2754, 0x2755, 0x2757, 0x2763, 0x2764, 0x2795, 0x2796, 0x2797, 0x27a1, 0x27b0,
    0x27bf, 0x2934, 0x2935, 0x2b05, 0x2b06, 0x2b07, 0x2b1b, 0x2b1c, 0x2b50, 0x2b55, 0x3030, 0x303d,
    0x3297, 0x3299, 0x1_f004, 0x1_f170, 0x1_f171, 0x1_f17e, 0x1_f17f, 0x1_f202, 0x1_f21a, 0x1_f22f,
    0x1_f237, 0x1_f30d, 0x1_f30e, 0x1_f30f, 0x1_f315, 0x1_f31c, 0x1_f321, 0x1_f324, 0x1_f325,
    0x1_f326, 0x1_f327, 0x1_f328, 0x1_f329, 0x1_f32a, 0x1_f32b, 0x1_f32c, 0x1_f336, 0x1_f378,
    0x1_f37d, 0x1_f393, 0x1_f396, 0x1_f397, 0x1_f399, 0x1_f39a, 0x1_f39b, 0x1_f39e, 0x1_f39f,
    0x1_f3a7, 0x1_f3ac, 0x1_f3ad, 0x1_f3ae, 0x1_f3c2, 0x1_f3c4, 0x1_f3c6, 0x1_f3ca, 0x1_f3cb,
    0x1_f3cc, 0x1_f3cd, 0x1_f3ce, 0x1_f3d4, 0x1_f3d5, 0x1_f3d6, 0x1_f3d7, 0x1_f3d8, 0x1_f3d9,
    0x1_f3da, 0x1_f3db, 0x1_f3dc, 0x1_f3dd, 0x1_f3de, 0x1_f3df, 0x1_f3e0, 0x1_f3ed, 0x1_f3f3,
    0x1_f3f5, 0x1_f3f7, 0x1_f408, 0x1_f415, 0x1_f41f, 0x1_f426, 0x1_f43f, 0x1_f441, 0x1_f442,
    0x1_f446, 0x1_f447, 0x1_f448, 0x1_f449, 0x1_f44d, 0x1_f44e, 0x1_f453, 0x1_f46a, 0x1_f47d,
    0x1_f4a3, 0x1_f4b0, 0x1_f4b3, 0x1_f4bb, 0x1_f4bf, 0x1_f4cb, 0x1_f4da, 0x1_f4df, 0x1_f4e4,
    0x1_f4e5, 0x1_f4e6, 0x1_f4ea, 0x1_f4eb, 0x1_f4ec, 0x1_f4ed, 0x1_f4f7, 0x1_f4f9, 0x1_f4fa,
    0x1_f4fb, 0x1_f4fd, 0x1_f508, 0x1_f50d, 0x1_f512, 0x1_f513, 0x1_f549, 0x1_f54a, 0x1_f550,
    0x1_f551, 0x1_f552, 0x1_f553, 0x1_f554, 0x1_f555, 0x1_f556, 0x1_f557, 0x1_f558, 0x1_f559,
    0x1_f55a, 0x1_f55b, 0x1_f55c, 0x1_f55d, 0x1_f55e, 0x1_f55f, 0x1_f560, 0x1_f561, 0x1_f562,
    0x1_f563, 0x1_f564, 0x1_f565, 0x1_f566, 0x1_f567, 0x1_f56f, 0x1_f570, 0x1_f573, 0x1_f574,
    0x1_f575, 0x1_f576, 0x1_f577, 0x1_f578, 0x1_f579, 0x1_f587, 0x1_f58a, 0x1_f58b, 0x1_f58c,
    0x1_f58d, 0x1_f590, 0x1_f5a5, 0x1_f5a8, 0x1_f5b1, 0x1_f5b2, 0x1_f5bc, 0x1_f5c2, 0x1_f5c3,
    0x1_f5c4, 0x1_f5d1, 0x1_f5d2, 0x1_f5d3, 0x1_f5dc, 0x1_f5dd, 0x1_f5de, 0x1_f5e1, 0x1_f5e3,
    0x1_f5e8, 0x1_f5ef, 0x1_f5f3, 0x1_f5fa, 0x1_f610, 0x1_f687, 0x1_f68d, 0x1_f691, 0x1_f694,
    0x1_f698, 0x1_f6ad, 0x1_f6b2, 0x1_f6b9, 0x1_f6ba, 0x1_f6bc, 0x1_f6cb, 0x1_f6cd, 0x1_f6ce,
    0x1_f6cf, 0x1_f6e0, 0x1_f6e1, 0x1_f6e2, 0x1_f6e3, 0x1_f6e4, 0x1_f6e5, 0x1_f6e9, 0x1_f6f0,
    0x1_f6f3,
];

/// True for a character that U+FE0F directly after it turns into an emoji.
pub(super) fn is_base(c: char) -> bool {
    BASES.binary_search(&u32::from(c)).is_ok()
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use crate::escape::{escape, line};

    /// Every base of an emoji presentation sequence in the 17.0.0 file, which
    /// 15.1.0 and 16.0.0 give alike.
    const SOURCE: &str = "\
0023 002A 0030..0039 00A9 00AE 203C 2049 2122 2139 2194..2199 21A9..21AA 231A..231B 2328 \
23CF 23E9..23F3 23F8..23FA 24C2 25AA..25AB 25B6 25C0 25FB..25FE 2600..2604 260E 2611 \
2614..2615 2618 261D 2620 2622..2623 2626 262A 262E..262F 2638..263A 2640 2642 \
2648..2653 265F..2660 2663 2665..2666 2668 267B 267E..267F 2692..2697 2699 269B..269C \
26A0..26A1 26A7 26AA..26AB 26B0..26B1 26BD..26BE 26C4..26C5 26C8 26CE..26CF 26D1 \
26D3..26D4 26E9..26EA 26F0..26F5 26F7..26FA 26FD 2702 2705 2708..270D 270F 2712 2714 \
2716 271D 2721 2728 2733..2734 2744 2747 274C 274E 2753..2755 2757 2763..2764 2795..2797 \
27A1 27B0 27BF 2934..2935 2B05..2B07 2B1B..2B1C 2B50 2B55 3030 303D 3297 3299 1F004 \
1F170..1F171 1F17E..1F17F 1F202 1F21A 1F22F 1F237 1F30D..1F30F 1F315 1F31C 1F321 \
1F324..1F32C 1F336 1F378 1F37D 1F393 1F396..1F397 1F399..1F39B 1F39E..1F39F 1F3A7 \
1F3AC..1F3AE 1F3C2 1F3C4 1F3C6 1F3CA..1F3CE 1F3D4..1F3E0 1F3ED 1F3F3 1F3F5 1F3F7 1F408 \
1F415 1F41F 1F426 1F43F 1F441..1F442 1F446..1F449 1F44D..1F44E 1F453 1F46A 1F47D 1F4A3 \
1F4B0 1F4B3 1F4BB 1F4BF 1F4CB 1F4DA 1F4DF 1F4E4..1F4E6 1F4EA..1F4ED 1F4F7 1F4F9..1F4FB \
1F4FD 1F508 1F50D 1F512..1F513 1F549..1F54A 1F550..1F567 1F56F..1F570 1F573..1F579 1F587 \
1F58A..1F58D 1F590 1F5A5 1F5A8 1F5B1..1F5B2 1F5BC 1F5C2..1F5C4 1F5D1..1F5D3 1F5DC..1F5DE \
1F5E1 1F5E3 1F5E8 1F5EF 1F5F3 1F5FA 1F610 1F687 1F68D 1F691 1F694 1F698 1F6AD 1F6B2 \
1F6B9..1F6BA 1F6BC 1F6CB 1F6CD..1F6CF 1F6E0..1F6E5 1F6E9 1F6F0 1F6F3";

    #[test]
    fn u_fe0f_stays_directly_after_an_emoji_base_only() {
        let bases: HashSet<u32> = SOURCE
            .split_whitespace()
            .flat_map(|word| {
                let (from, to) = word.split_once("..").unwrap_or((word, word));
                let n = |text| u32::from_str_radix(text, 16).unwrap();
                n(from)..=n(to)
            })
            .collect();
        let mut kept = 0;
        for c in '\0'..=char::MAX {
            let text = format!("{c}\u{fe0f}");
            let shown = line(&text);
            let base = bases.contains(&u32::from(c));
            if base && !c.is_ascii() {
                assert_eq!(shown, text, "U+{:04X}", u32::from(c));
                assert_eq!(escape(text.as_bytes()), text);
                kept += 1;
            } else {
                assert!(shown.ends_with("\\u{fe0f}"), "U+{:04X}", u32::from(c));
            }
        }
        assert_eq!(kept, 359);
    }

    #[test]
    fn u_fe0f_elsewhere_and_u_200d_are_escaped() {
        for (text, shown) in [
            ("\u{2764}\u{fe0f}.txt", "\u{2764}\u{fe0f}.txt"),
            ("\u{2764}\u{fe0f}\u{fe0f}", "\u{2764}\u{fe0f}\\u{fe0f}"),
            ("\u{2764}\u{fe0e}\u{fe0f}", "\u{2764}\\u{fe0e}\\u{fe0f}"),
            ("\u{2764}a\u{fe0f}", "\u{2764}a\\u{fe0f}"),
            ("\u{fe0f}a", "\\u{fe0f}a"),
            (
                "\u{2764}\u{fe0f}\u{200d}\u{1f525}",
                "\u{2764}\u{fe0f}\\u{200d}\u{1f525}",
            ),
        ] {
            assert_eq!(escape(text.as_bytes()), shown);
            assert_eq!(line(text), shown);
        }
        // Not directly: a byte that is no UTF-8 is between them.
        assert_eq!(
            escape(b"\xe2\x9d\xa4\xff\xef\xb8\x8f"),
            "\u{2764}\\xff\\u{fe0f}"
        );
    }
}
