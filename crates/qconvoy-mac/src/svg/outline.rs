//! Outlines of the SVG elements: circles, rounded rectangles and path data
//! as move, line, cubic and close segments.

use std::f64::consts::PI;

use super::{Point, Seg, numbers};

const KAPPA: f64 = 0.552_284_749_830_793_4;

pub(super) fn circle(cx: f64, cy: f64, r: f64) -> Vec<Seg> {
    let k = r * KAPPA;
    let p = |x: f64, y: f64| Point {
        x: cx + x,
        y: cy + y,
    };
    vec![
        Seg::Move(p(r, 0.0)),
        Seg::Cubic(p(r, k), p(k, r), p(0.0, r)),
        Seg::Cubic(p(-k, r), p(-r, k), p(-r, 0.0)),
        Seg::Cubic(p(-r, -k), p(-k, -r), p(0.0, -r)),
        Seg::Cubic(p(k, -r), p(r, -k), p(r, 0.0)),
        Seg::Close,
    ]
}

pub(super) fn rect(x: f64, y: f64, w: f64, h: f64, rx: f64) -> Vec<Seg> {
    let r = rx.min(w / 2.0).min(h / 2.0);
    let k = r * (1.0 - KAPPA);
    let p = |px: f64, py: f64| Point { x: px, y: py };
    let (l, t, rr, b) = (x, y, x + w, y + h);
    vec![
        Seg::Move(p(l + r, t)),
        Seg::Line(p(rr - r, t)),
        Seg::Cubic(p(rr - k, t), p(rr, t + k), p(rr, t + r)),
        Seg::Line(p(rr, b - r)),
        Seg::Cubic(p(rr, b - k), p(rr - k, b), p(rr - r, b)),
        Seg::Line(p(l + r, b)),
        Seg::Cubic(p(l + k, b), p(l, b - k), p(l, b - r)),
        Seg::Line(p(l, t + r)),
        Seg::Cubic(p(l, t + k), p(l + k, t), p(l + r, t)),
        Seg::Close,
    ]
}

/// The path data `d`.
pub(super) fn path(d: &str) -> Result<Vec<Seg>, String> {
    let mut out = Vec::new();
    let mut cur = Point { x: 0.0, y: 0.0 };
    let mut start = cur;
    let mut chunks: Vec<(char, Vec<f64>)> = Vec::new();
    let mut args = String::new();
    let mut cmd: Option<char> = None;
    for c in d.chars() {
        if c.is_ascii_alphabetic() && c != 'e' && c != 'E' {
            if let Some(k) = cmd {
                chunks.push((k, numbers(&args)?));
            }
            cmd = Some(c);
            args.clear();
        } else {
            args.push(c);
        }
    }
    if let Some(k) = cmd {
        chunks.push((k, numbers(&args)?));
    }
    for (k, a) in chunks {
        let rel = k.is_ascii_lowercase();
        let base = |p: Point| if rel { p } else { Point { x: 0.0, y: 0.0 } };
        let arity = match k.to_ascii_uppercase() {
            'M' | 'L' => 2,
            'H' | 'V' => 1,
            'C' => 6,
            'A' => 7,
            'Z' => 0,
            other => return Err(format!("unsupported path command {other}")),
        };
        if arity == 0 {
            out.push(Seg::Close);
            cur = start;
            continue;
        }
        if a.is_empty() || a.len() % arity != 0 {
            return Err(format!("path command {k} with {} numbers", a.len()));
        }
        for (i, n) in a.chunks(arity).enumerate() {
            let o = base(cur);
            let pt = |x: f64, y: f64| Point {
                x: o.x + x,
                y: o.y + y,
            };
            match (k.to_ascii_uppercase(), n) {
                ('M', [x, y]) => {
                    cur = pt(*x, *y);
                    if i == 0 {
                        start = cur;
                        out.push(Seg::Move(cur));
                    } else {
                        out.push(Seg::Line(cur));
                    }
                }
                ('L', [x, y]) => {
                    cur = pt(*x, *y);
                    out.push(Seg::Line(cur));
                }
                ('H', [x]) => {
                    cur = Point {
                        x: o.x + x,
                        y: cur.y,
                    };
                    out.push(Seg::Line(cur));
                }
                ('V', [y]) => {
                    cur = Point {
                        x: cur.x,
                        y: o.y + y,
                    };
                    out.push(Seg::Line(cur));
                }
                ('C', [x1, y1, x2, y2, x, y]) => {
                    let end = pt(*x, *y);
                    out.push(Seg::Cubic(pt(*x1, *y1), pt(*x2, *y2), end));
                    cur = end;
                }
                ('A', [rx, ry, _, large, sweep, x, y]) => {
                    let end = pt(*x, *y);
                    if (rx - ry).abs() > 1e-9 {
                        return Err("elliptical arcs are not supported".into());
                    }
                    out.extend(arc(cur, end, *rx, *large != 0.0, *sweep != 0.0));
                    cur = end;
                }
                _ => return Err(format!("path command {k}")),
            }
        }
    }
    Ok(out)
}

/// A circular arc from `from` to `to` of radius `r` as cubic segments
/// (SVG implementation notes, F.6.5), at most a quarter turn each.
fn arc(from: Point, to: Point, r: f64, large: bool, sweep: bool) -> Vec<Seg> {
    let (dx, dy) = ((from.x - to.x) / 2.0, (from.y - to.y) / 2.0);
    let half = (dx * dx + dy * dy).sqrt();
    if half < 1e-12 || r <= 0.0 {
        return vec![Seg::Line(to)];
    }
    let r = r.max(half);
    let mut h = (r * r - half * half).max(0.0).sqrt() / half;
    if large == sweep {
        h = -h;
    }
    let c = Point {
        x: (from.x + to.x) / 2.0 + h * dy,
        y: (from.y + to.y) / 2.0 - h * dx,
    };
    let a0 = (from.y - c.y).atan2(from.x - c.x);
    let mut sweep_angle = (to.y - c.y).atan2(to.x - c.x) - a0;
    if sweep && sweep_angle < 0.0 {
        sweep_angle += 2.0 * PI;
    } else if !sweep && sweep_angle > 0.0 {
        sweep_angle -= 2.0 * PI;
    }
    let n = (sweep_angle.abs() / (PI / 2.0)).ceil().max(1.0);
    let step = sweep_angle / n;
    let k = 4.0 / 3.0 * (step / 4.0).tan();
    let mut out = Vec::new();
    let mut a = a0;
    for i in 0..(n as u32) {
        let b = a + step;
        let (ca, sa, cb, sb) = (a.cos(), a.sin(), b.cos(), b.sin());
        let end = if i + 1 == n as u32 {
            to
        } else {
            Point {
                x: c.x + r * cb,
                y: c.y + r * sb,
            }
        };
        out.push(Seg::Cubic(
            Point {
                x: c.x + r * (ca - k * sa),
                y: c.y + r * (sa + k * ca),
            },
            Point {
                x: c.x + r * (cb + k * sb),
                y: c.y + r * (sb - k * cb),
            },
            end,
        ));
        a = b;
    }
    out
}
