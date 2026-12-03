//! Renders windows to PNG through GTK's own renderer, so an image holds the
//! window and its client-side title bar and nothing else on the screen.

use std::path::Path;

use gtk4::prelude::*;
use gtk4::{graphene, gsk};

/// Space between the two windows of [`pair`], in pixels.
const GAP: f32 = 24.0;

/// Appends `w` as drawn now at the snapshot's origin; its size.
fn append(snap: &gtk4::Snapshot, w: &gtk4::Widget) -> (f32, f32) {
    let (width, height) = (w.width(), w.height());
    gtk4::WidgetPaintable::new(Some(w)).snapshot(snap, f64::from(width), f64::from(height));
    #[allow(clippy::cast_precision_loss)]
    (width as f32, height as f32)
}

fn render(w: &gtk4::Widget, node: &gsk::RenderNode, width: f32, height: f32, path: &Path) {
    let renderer = w.native().and_then(|n| n.renderer()).unwrap();
    let area = graphene::Rect::new(0.0, 0.0, width, height);
    let texture = renderer.render_texture(node, Some(&area));
    texture.save_to_png(path).unwrap();
    println!("shots: {}", path.display());
}

/// Writes `w` to `path`.
pub fn save(w: &impl IsA<gtk4::Widget>, path: &Path) {
    let w = w.as_ref();
    let snap = gtk4::Snapshot::new();
    let (width, height) = append(&snap, w);
    render(w, &snap.to_node().unwrap(), width, height, path);
}

/// Writes `left` and `right` side by side, tops aligned, on a transparent
/// background.
pub fn pair(left: &impl IsA<gtk4::Widget>, right: &impl IsA<gtk4::Widget>, path: &Path) {
    let snap = gtk4::Snapshot::new();
    let (lw, lh) = append(&snap, left.as_ref());
    snap.translate(&graphene::Point::new(lw + GAP, 0.0));
    let (rw, rh) = append(&snap, right.as_ref());
    let node = snap.to_node().unwrap();
    render(left.as_ref(), &node, lw + GAP + rw, lh.max(rh), path);
}
