//! Window sizes between logical (96 DPI) and physical pixels. Both
//! directions round to nearest, so a saved size reopens and saves again
//! unchanged at every scale of 100 % or more; truncating would lose a pixel
//! per launch at 150 %.

/// `logical` at `dpi`, rounded to nearest.
pub fn to_physical(logical: u32, dpi: u32) -> i32 {
    let dpi = u64::from(dpi.max(1));
    let px = (u64::from(logical) * dpi + 48) / 96;
    i32::try_from(px).unwrap_or(i32::MAX)
}

/// `px` at `dpi` as a logical size, rounded to nearest; 0 for a negative
/// size.
pub fn to_logical(px: i32, dpi: u32) -> u32 {
    let Ok(px) = u64::try_from(px) else {
        return 0;
    };
    let dpi = u64::from(dpi.max(1));
    u32::try_from((px * 96 + dpi / 2) / dpi).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_logical_size_round_trips_at_every_scale() {
        for dpi in [96, 120, 144, 168, 192, 216, 240, 288, 384] {
            for logical in 1..=5000 {
                let back = to_logical(to_physical(logical, dpi), dpi);
                assert_eq!(back, logical, "{logical} at {dpi} DPI");
            }
        }
        assert_eq!(to_physical(785, 144), 1178);
        assert_eq!(to_logical(-1, 144), 0);
    }
}
