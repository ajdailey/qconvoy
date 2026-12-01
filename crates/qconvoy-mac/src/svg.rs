//! The SVG subset the icons in `assets/icons/` use, read into outlines a
//! frontend strokes and fills: `svg`, `rect` (with `rx`), `circle`, `line`
//! and `path` (`M L H V C A Z`, absolute and relative), with `fill`,
//! `stroke`, `stroke-width`, `stroke-opacity`, `stroke-linecap`,
//! `stroke-linejoin` and `translate`/`scale` transforms; the root's paint
//! attributes are inherited. Anything else is an error, so an icon using
//! more fails its test rather than drawing wrong.

use std::f64::consts::PI;

/// A point in the view box, y down.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    /// X.
    pub x: f64,
    /// Y.
    pub y: f64,
}

/// One outline segment.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Seg {
    /// Start a subpath.
    Move(Point),
    /// A straight line.
    Line(Point),
    /// A cubic curve: two control points and the end.
    Cubic(Point, Point, Point),
    /// Close the subpath.
    Close,
}

/// A paint: the caller's ink (`currentColor`) or a fixed RGB.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Paint {
    /// `currentColor`.
    Ink,
    /// `0xRRGGBB`.
    Rgb(u32),
}

/// A stroke.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stroke {
    /// The paint.
    pub paint: Paint,
    /// `stroke-opacity`.
    pub opacity: f64,
    /// The width after the transform.
    pub width: f64,
    /// `stroke-linecap="round"`.
    pub round_cap: bool,
    /// `stroke-linejoin="round"`.
    pub round_join: bool,
}

/// One element.
#[derive(Debug, Clone, PartialEq)]
pub struct Shape {
    /// The outline.
    pub segs: Vec<Seg>,
    /// The fill, if any.
    pub fill: Option<Paint>,
    /// The stroke, if any.
    pub stroke: Option<Stroke>,
}

/// A read icon.
#[derive(Debug, Clone, PartialEq)]
pub struct Svg {
    /// The view box side (every icon is square).
    pub side: f64,
    /// The elements in paint order.
    pub shapes: Vec<Shape>,
}

/// Paint attributes, inherited from the root.
#[derive(Debug, Clone, Copy)]
struct Style {
    fill: Option<Paint>,
    stroke: Option<Paint>,
    width: f64,
    opacity: f64,
    round_cap: bool,
    round_join: bool,
}

/// An affine transform `[a b c d e f]`: x' = a x + c y + e, y' = b x + d y + f.
#[derive(Debug, Clone, Copy)]
struct Affine([f64; 6]);

impl Affine {
    const ID: Affine = Affine([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);

    fn then(self, inner: Affine) -> Affine {
        let [a, b, c, d, e, f] = self.0;
        let [p, q, r, s, t, u] = inner.0;
        Affine([
            a * p + c * q,
            b * p + d * q,
            a * r + c * s,
            b * r + d * s,
            a * t + c * u + e,
            b * t + d * u + f,
        ])
    }

    fn apply(self, p: Point) -> Point {
        let [a, b, c, d, e, f] = self.0;
        Point {
            x: a * p.x + c * p.y + e,
            y: b * p.x + d * p.y + f,
        }
    }

    fn scale(self) -> f64 {
        let [a, b, c, d, _, _] = self.0;
        (a * d - b * c).abs().sqrt()
    }
}

/// Reads `text`.
pub fn parse(text: &str) -> Result<Svg, String> {
    let mut side = None;
    let mut root = Style {
        fill: Some(Paint::Rgb(0)),
        stroke: None,
        width: 1.0,
        opacity: 1.0,
        round_cap: false,
        round_join: false,
    };
    let mut shapes = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find('<') {
        rest = rest.get(start + 1..).unwrap_or("");
        if rest.starts_with('?') || rest.starts_with('!') || rest.starts_with('/') {
            let end = rest.find('>').ok_or("unclosed tag")?;
            rest = rest.get(end + 1..).unwrap_or("");
            continue;
        }
        let end = rest.find('>').ok_or("unclosed tag")?;
        let tag = rest.get(..end).unwrap_or("").trim_end_matches('/');
        rest = rest.get(end + 1..).unwrap_or("");
        let name_end = tag.find(char::is_whitespace).unwrap_or(tag.len());
        let name = tag.get(..name_end).unwrap_or("");
        let attrs = attributes(tag.get(name_end..).unwrap_or(""))?;
        let get = |k: &str| attrs.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
        let num = |k: &str| -> Result<f64, String> {
            get(k)
                .ok_or_else(|| format!("{name} without {k}"))?
                .trim()
                .parse::<f64>()
                .map_err(|e| format!("{name} {k}: {e}"))
        };
        if name == "svg" {
            let vb = get("viewBox").ok_or("svg without viewBox")?;
            let v = numbers(vb)?;
            side = v.get(2).copied();
            root = style(&attrs, root)?;
            continue;
        }
        let st = style(&attrs, root)?;
        let tf = match get("transform") {
            Some(t) => transform(t)?,
            None => Affine::ID,
        };
        let segs = match name {
            "path" => path(get("d").ok_or("path without d")?)?,
            "circle" => circle(num("cx")?, num("cy")?, num("r")?),
            "line" => vec![
                Seg::Move(Point {
                    x: num("x1")?,
                    y: num("y1")?,
                }),
                Seg::Line(Point {
                    x: num("x2")?,
                    y: num("y2")?,
                }),
            ],
            "rect" => rect(
                num("x")?,
                num("y")?,
                num("width")?,
                num("height")?,
                get("rx").map_or(Ok(0.0), |_| num("rx"))?,
            ),
            other => return Err(format!("unsupported element {other}")),
        };
        let segs = segs
            .into_iter()
            .map(|s| match s {
                Seg::Move(p) => Seg::Move(tf.apply(p)),
                Seg::Line(p) => Seg::Line(tf.apply(p)),
                Seg::Cubic(a, b, c) => Seg::Cubic(tf.apply(a), tf.apply(b), tf.apply(c)),
                Seg::Close => Seg::Close,
            })
            .collect();
        shapes.push(Shape {
            segs,
            fill: st.fill,
            stroke: st.stroke.map(|paint| Stroke {
                paint,
                opacity: st.opacity,
                width: st.width * tf.scale(),
                round_cap: st.round_cap,
                round_join: st.round_join,
            }),
        });
    }
    Ok(Svg {
        side: side.ok_or("no svg element")?,
        shapes,
    })
}

fn attributes(text: &str) -> Result<Vec<(String, String)>, String> {
    let mut out = Vec::new();
    let mut rest = text.trim();
    while !rest.is_empty() {
        let eq = rest
            .find('=')
            .ok_or_else(|| format!("bad attribute {rest}"))?;
        let name = rest.get(..eq).unwrap_or("").trim().to_string();
        let after = rest.get(eq + 1..).unwrap_or("").trim_start();
        let quote = after.chars().next().ok_or("attribute without value")?;
        let body = after.get(1..).unwrap_or("");
        let close = body.find(quote).ok_or("unclosed attribute")?;
        out.push((name, body.get(..close).unwrap_or("").to_string()));
        rest = body.get(close + 1..).unwrap_or("").trim_start();
    }
    Ok(out)
}

fn paint(v: &str) -> Result<Option<Paint>, String> {
    match v {
        "none" => Ok(None),
        "currentColor" => Ok(Some(Paint::Ink)),
        hex if hex.len() == 7 && hex.starts_with('#') => u32::from_str_radix(&hex[1..], 16)
            .map(|c| Some(Paint::Rgb(c)))
            .map_err(|e| format!("color {hex}: {e}")),
        other => Err(format!("unsupported paint {other}")),
    }
}

fn style(attrs: &[(String, String)], mut st: Style) -> Result<Style, String> {
    for (k, v) in attrs {
        match k.as_str() {
            "fill" => st.fill = paint(v)?,
            "stroke" => st.stroke = paint(v)?,
            "stroke-width" => st.width = v.parse().map_err(|_| format!("stroke-width {v}"))?,
            "stroke-opacity" => st.opacity = v.parse().map_err(|_| format!("opacity {v}"))?,
            "stroke-linecap" => st.round_cap = v == "round",
            "stroke-linejoin" => st.round_join = v == "round",
            "xmlns" | "viewBox" | "width" | "height" | "d" | "cx" | "cy" | "r" | "rx" | "x"
            | "y" | "x1" | "y1" | "x2" | "y2" | "transform" | "version" | "encoding" => {}
            other => return Err(format!("unsupported attribute {other}")),
        }
    }
    Ok(st)
}

fn transform(text: &str) -> Result<Affine, String> {
    let mut out = Affine::ID;
    let mut rest = text.trim();
    while !rest.is_empty() {
        let open = rest.find('(').ok_or("bad transform")?;
        let close = rest.find(')').ok_or("bad transform")?;
        let name = rest.get(..open).unwrap_or("").trim();
        let args = numbers(rest.get(open + 1..close).unwrap_or(""))?;
        let one = |i: usize, d: f64| args.get(i).copied().unwrap_or(d);
        let step = match name {
            "translate" => Affine([1.0, 0.0, 0.0, 1.0, one(0, 0.0), one(1, 0.0)]),
            "scale" => Affine([one(0, 1.0), 0.0, 0.0, one(1, one(0, 1.0)), 0.0, 0.0]),
            other => return Err(format!("unsupported transform {other}")),
        };
        out = out.then(step);
        rest = rest.get(close + 1..).unwrap_or("").trim_start();
    }
    Ok(out)
}

/// The numbers of `text`: separators are blanks and commas, and a sign or a
/// second decimal point starts a new number (`-.7.4` is -0.7 and 0.4).
fn numbers(text: &str) -> Result<Vec<f64>, String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut dot = false;
    let flush = |cur: &mut String, out: &mut Vec<f64>| -> Result<(), String> {
        if !cur.is_empty() {
            out.push(cur.parse().map_err(|_| format!("number {cur}"))?);
            cur.clear();
        }
        Ok(())
    };
    for c in text.chars() {
        match c {
            '0'..='9' => cur.push(c),
            '.' if dot => {
                flush(&mut cur, &mut out)?;
                cur.push('.');
            }
            '.' => {
                dot = true;
                cur.push('.');
                continue;
            }
            '-' | '+' if !cur.ends_with(['e', 'E']) => {
                flush(&mut cur, &mut out)?;
                cur.push(c);
            }
            '-' | '+' | 'e' | 'E' => cur.push(c),
            ' ' | ',' | '\t' | '\n' | '\r' => flush(&mut cur, &mut out)?,
            other => return Err(format!("unexpected {other} in numbers")),
        }
        if !cur.contains('.') {
            dot = false;
        }
    }
    flush(&mut cur, &mut out)?;
    Ok(out)
}

const KAPPA: f64 = 0.552_284_749_830_793_4;

fn circle(cx: f64, cy: f64, r: f64) -> Vec<Seg> {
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

fn rect(x: f64, y: f64, w: f64, h: f64, rx: f64) -> Vec<Seg> {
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
fn path(d: &str) -> Result<Vec<Seg>, String> {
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

#[cfg(test)]
mod tests {
    use super::*;

    fn end(s: &Seg) -> Option<Point> {
        match s {
            Seg::Move(p) | Seg::Line(p) | Seg::Cubic(_, _, p) => Some(*p),
            Seg::Close => None,
        }
    }

    #[test]
    fn numbers_split_on_signs_and_second_points() {
        assert_eq!(
            numbers("-.7.4-1 .9-1 1.6").unwrap(),
            [-0.7, 0.4, -1.0, 0.9, -1.0, 1.6]
        );
        assert_eq!(numbers("1e-2,3").unwrap(), [0.01, 3.0]);
    }

    #[test]
    fn relative_commands_and_close_return_to_the_start() {
        let segs = path("M1.5 14v-12h4.5l1.5 1.5h5.5v3z").unwrap();
        let ends: Vec<_> = segs.iter().filter_map(end).collect();
        assert_eq!(ends[1], Point { x: 1.5, y: 2.0 });
        assert_eq!(ends[3], Point { x: 7.5, y: 3.5 });
        assert_eq!(segs.last(), Some(&Seg::Close));
    }

    #[test]
    fn an_arc_ends_at_its_end_point_on_its_circle() {
        let segs = path("M13 8a5 5 0 1 1-1.5-3.6").unwrap();
        let last = segs.iter().rev().find_map(end).unwrap();
        assert!((last.x - 11.5).abs() < 1e-9 && (last.y - 4.4).abs() < 1e-9);
        assert!(segs.len() >= 4, "a large arc takes several quarter turns");
    }

    #[test]
    fn a_transform_mirrors_points_and_scales_widths() {
        let svg = parse(
            "<svg viewBox=\"0 0 256 256\"><line x1=\"10\" y1=\"0\" x2=\"20\" y2=\"0\" \
             stroke=\"#000000\" stroke-width=\"4\" transform=\"translate(240,0) scale(-1,1)\"/></svg>",
        )
        .unwrap();
        let s = &svg.shapes[0];
        assert_eq!(s.segs[0], Seg::Move(Point { x: 230.0, y: 0.0 }));
        assert_eq!(s.stroke.unwrap().width, 4.0);
    }

    #[test]
    fn unsupported_input_is_an_error() {
        assert!(parse("<svg viewBox=\"0 0 16 16\"><ellipse cx=\"1\"/></svg>").is_err());
        assert!(path("M0 0Q1 1 2 2").is_err());
        assert!(paint("red").is_err());
    }
}
