//! Every icon in `assets/icons/` reads with the SVG subset the crate draws.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use qconvoy_mac::svg::parse;

#[test]
fn every_icon_reads() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/icons");
    let mut read = 0;
    for dir in ["ui", "app"] {
        for entry in std::fs::read_dir(root.join(dir)).unwrap() {
            let path = entry.unwrap().path();
            let svg = parse(&std::fs::read_to_string(&path).unwrap())
                .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            assert!(!svg.shapes.is_empty(), "{}", path.display());
            assert!(svg.side == 16.0 || svg.side == 256.0, "{}", path.display());
            read += 1;
        }
    }
    assert!(read > 20);
}
