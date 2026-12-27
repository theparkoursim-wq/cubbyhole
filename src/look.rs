//! The parts of a widget: how much room they take, and how they are drawn.

use crate::Result;
use rhai::{Array, Dynamic, Map};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    time::{Duration, Instant},
};
pub use tiny_skia::Pixmap;
use tiny_skia::{Color, FillRule, LineCap, LineJoin, Paint, Path, PathBuilder, Rect, Stroke, Transform};
use ttf_parser::{Face, GlyphId, OutlineBuilder, Tag};

#[derive(Clone, Debug)]
pub enum Kind {
    Row,
    Column,
    Stack,
    Space,
    Text(String),
    Bar(f32),
    Ring(f32),
    Line(Vec<f32>),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Align {
    Start,
    Center,
    End,
}

#[derive(Clone, Debug)]
pub struct Style {
    pub size: f32,
    pub weight: f32,
    pub label: bool,
    pub wrap: bool,
    pub color: Color,
    pub track: Color,
    pub fill: Option<Color>,
    pub border: Option<Color>,
    pub thick: f32,
    pub round: f32,
    pub pad: [f32; 2],
    pub gap: f32,
    pub grow: f32,
    pub width: Option<f32>,
    pub height: Option<f32>,
    pub align: Align,
    pub across: Align,
    pub most: Option<f32>,
    pub click: Option<String>,
}

const KEYS: &str = "size, weight, bold, label, wrap, color, track, fill, border, thick, round, pad, gap, grow, width, height, align, across, most, click";

#[derive(Clone, Debug)]
pub struct Node {
    pub kind: Kind,
    pub style: Style,
    pub kids: Vec<Node>,
    deep: usize,
}

fn number(key: &str, v: &Dynamic) -> Result<f32> {
    let n = v
        .as_float()
        .map(|f| f as f32)
        .or_else(|_| v.as_int().map(|i| i as f32))
        .map_err(|t| format!("`{key}` must be a number, not {t}"))?;
    if !n.is_finite() || !(0.0..=4000.0).contains(&n) {
        return Err(format!("`{key}` must be between 0 and 4000").into());
    }
    Ok(n)
}

fn color(key: &str, v: &Dynamic) -> Result<Color> {
    let text = v.clone().into_string().unwrap_or_default();
    let hex = text.strip_prefix('#').filter(|h| (h.len() == 6 || h.len() == 8) && h.is_ascii());
    let part = |i: usize| hex.and_then(|h| u8::from_str_radix(h.get(i..i + 2)?, 16).ok());
    match (part(0), part(2), part(4)) {
        (Some(r), Some(g), Some(b)) => Ok(Color::from_rgba8(r, g, b, part(6).unwrap_or(255))),
        _ => Err(format!("`{key}` must be a color like \"#d8412f\"").into()),
    }
}

fn align(key: &str, v: &Dynamic) -> Result<Align> {
    match v.clone().into_string().unwrap_or_default().as_str() {
        "start" => Ok(Align::Start),
        "center" => Ok(Align::Center),
        "end" => Ok(Align::End),
        _ => Err(format!("`{key}` must be \"start\", \"center\" or \"end\"").into()),
    }
}

impl Default for Style {
    fn default() -> Style {
        let ink = Color::from_rgba8(0x1d, 0x23, 0x21, 255);
        Style {
            size: 16.0,
            weight: 400.0,
            label: false,
            wrap: false,
            color: ink,
            track: Color::from_rgba8(0x1d, 0x23, 0x21, 0x26),
            fill: None,
            border: None,
            thick: 2.0,
            round: 0.0,
            pad: [0.0; 2],
            gap: 0.0,
            grow: 0.0,
            width: None,
            height: None,
            align: Align::Start,
            across: Align::Start,
            most: None,
            click: None,
        }
    }
}

impl Style {
    pub fn read(map: &Map) -> Result<Style> {
        let mut s = Style::default();
        for (key, v) in map {
            let on = || v.as_bool().map_err(|_| format!("`{key}` must be true or false"));
            match key.as_str() {
                "size" => s.size = number(key, v)?.clamp(1.0, 600.0),
                "weight" => s.weight = number(key, v)?.clamp(100.0, 900.0),
                "bold" => s.weight = if on()? { 700.0 } else { 400.0 },
                "label" => s.label = on()?,
                "wrap" => s.wrap = on()?,
                "color" => s.color = color(key, v)?,
                "track" => s.track = color(key, v)?,
                "fill" => s.fill = Some(color(key, v)?),
                "border" => s.border = Some(color(key, v)?),
                "thick" => s.thick = number(key, v)?,
                "round" => s.round = number(key, v)?,
                "pad" => match v.clone().try_cast::<Array>().as_deref() {
                    Some([x, y]) => s.pad = [number(key, x)?, number(key, y)?],
                    Some(_) => return Err("`pad` takes one number, or two: [sides, top and bottom]".into()),
                    None => s.pad = [number(key, v)?; 2],
                },
                "gap" => s.gap = number(key, v)?,
                "grow" => s.grow = number(key, v)?,
                "width" => s.width = Some(number(key, v)?),
                "height" => s.height = Some(number(key, v)?),
                "align" => s.align = align(key, v)?,
                "across" => s.across = align(key, v)?,
                "most" => s.most = Some(number(key, v)?),
                "click" => s.click = Some(v.clone().into_string().map_err(|_| "`click` must be a name in quotes")?),
                _ => return Err(format!("there is no `{key}`. A part takes: {KEYS}").into()),
            }
        }
        Ok(s)
    }
}

struct Outline(PathBuilder);
impl OutlineBuilder for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.move_to(x, -y);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.0.line_to(x, -y);
    }
    fn quad_to(&mut self, a: f32, b: f32, x: f32, y: f32) {
        self.0.quad_to(a, -b, x, -y);
    }
    fn curve_to(&mut self, a: f32, b: f32, c: f32, d: f32, x: f32, y: f32) {
        self.0.cubic_to(a, -b, c, -d, x, -y);
    }
    fn close(&mut self) {
        self.0.close();
    }
}

type Shape = (f32, Option<Path>);

/// Two typefaces: a narrow one for labels and big numbers, a clear one for reading.
struct Type {
    faces: [Face<'static>; 2],
    /// A letter's width and outline, by face, weight and letter.
    letters: RefCell<HashMap<(bool, u16, char), Shape>>,
}

impl Type {
    fn new() -> Type {
        let face = |data: &'static [u8]| Face::parse(data, 0).expect("the fonts in the program are whole");
        let faces = [
            face(include_bytes!("../assets/Atkinson.ttf")),
            face(include_bytes!("../assets/BigShoulders.ttf")),
        ];
        Type {
            faces,
            letters: RefCell::default(),
        }
    }

    /// Width and outline for a size of one point.
    fn letter(&self, s: &Style, c: char) -> Shape {
        let key = (s.label, s.weight as u16, c);
        if let Some(l) = self.letters.borrow().get(&key) {
            return l.clone();
        }
        let mut face = self.faces[s.label as usize].clone();
        face.set_variation(Tag::from_bytes(b"wght"), s.weight);
        face.set_variation(Tag::from_bytes(b"opsz"), 24.0);
        let id = face.glyph_index(c).unwrap_or(GlyphId(0));
        let one = 1.0 / face.units_per_em() as f32;
        let mut wide = face.glyph_hor_advance(id).unwrap_or(0) as f32 * one;
        let mut o = Outline(PathBuilder::new());
        face.outline_glyph(id, &mut o);
        let mut path = o.0.finish().and_then(|p| p.transform(Transform::from_scale(one, one)));
        if c.is_ascii_digit() {
            // Every digit gets the same room, so a clock does not shake.
            let zero = face.glyph_index('0').and_then(|z| face.glyph_hor_advance(z)).unwrap_or(0) as f32 * one;
            path = path.and_then(|p| p.transform(Transform::from_translate((zero - wide) / 2.0, 0.0)));
            wide = zero;
        }
        let mut all = self.letters.borrow_mut();
        if all.len() > 2000 {
            all.clear();
        }
        all.insert(key, (wide, path.clone()));
        (wide, path)
    }

    fn width(&self, s: &Style, text: &str) -> f32 {
        text.chars().map(|c| self.letter(s, c).0).sum::<f32>() * s.size
    }
}

thread_local! {
    static TYPE: Type = Type::new();
}

const HIGH: f32 = 1.2;
/// So much room that nothing has to fit.
const FREE: f32 = 1e6;

/// The lines of a text: broken to fit when it wraps, or cut with an ellipsis.
fn lines(t: &Type, s: &Style, text: &str, room: f32) -> Vec<String> {
    let mut out = vec![];
    for part in text.lines() {
        if !s.wrap {
            let mut line = part.to_string();
            if t.width(s, &line) > room + 0.5 {
                while !line.is_empty() && t.width(s, &line) + t.width(s, "…") > room {
                    line.pop();
                }
                line = format!("{}…", line.trim_end());
            }
            out.push(line);
            continue;
        }
        let mut line = String::new();
        for word in part.split_whitespace() {
            let longer = if line.is_empty() { word.to_string() } else { format!("{line} {word}") };
            if !line.is_empty() && t.width(s, &longer) > room + 0.5 {
                out.push(std::mem::replace(&mut line, word.into()));
            } else {
                line = longer;
            }
        }
        out.push(line);
    }
    out
}

/// A place that answers to a click.
pub type Spot = (Rect, String);

/// Parts inside parts: more than anyone needs, and less than what breaks the program.
pub const DEEPEST: usize = 40;
/// The longest text, in letters.
pub const LONGEST: usize = 2000;
/// How long a picture may take, after the code has ended.
const TIME: Duration = Duration::from_millis(700);

thread_local! {
    static END: Cell<Option<Instant>> = const { Cell::new(None) };
}

fn late() -> bool {
    END.get().is_some_and(|e| Instant::now() > e)
}

impl Node {
    pub fn new(kind: Kind, style: Style) -> Node {
        Node {
            kind,
            style,
            kids: vec![],
            deep: 1,
        }
    }

    pub fn add(&mut self, kid: Node) -> Result<()> {
        self.deep = self.deep.max(kid.deep + 1);
        self.kids.push(kid);
        if self.deep > DEEPEST {
            Err(format!("there are more than {DEEPEST} parts one inside another").into())
        } else {
            Ok(())
        }
    }

    /// The room this part wants, when it can have `room` at most.
    pub fn wants(&self, room: f32) -> (f32, f32) {
        if late() {
            return (0.0, 0.0);
        }
        let s = &self.style;
        let [px, py] = s.pad;
        let inside = (s.width.unwrap_or(room) - px * 2.0).max(0.0);
        let gaps = s.gap * self.kids.len().saturating_sub(1) as f32;
        let (w, h) = match &self.kind {
            Kind::Text(text) => TYPE.with(|t| {
                let l = lines(t, s, text, inside);
                (l.iter().map(|l| t.width(s, l)).fold(0.0, f32::max), l.len().max(1) as f32 * s.size * HIGH)
            }),
            Kind::Row => {
                let kids = self.widths(inside);
                (kids.iter().map(|k| k.0).sum::<f32>() + gaps, kids.iter().map(|k| k.1).fold(0.0, f32::max))
            }
            Kind::Column => {
                let kids = self.kids.iter().map(|k| k.wants(inside));
                let (w, h) = kids.fold((0.0f32, 0.0), |a, k| (a.0.max(k.0), a.1 + k.1));
                (w, h + gaps)
            }
            Kind::Stack => self
                .kids
                .iter()
                .map(|k| k.wants(inside))
                .fold((0.0, 0.0), |a: (f32, f32), k| (a.0.max(k.0), a.1.max(k.1))),
            Kind::Space => (0.0, 0.0),
            Kind::Bar(_) => (60.0, 8.0),
            Kind::Ring(_) => (64.0, 64.0),
            Kind::Line(_) => (60.0, 32.0),
        };
        (s.width.unwrap_or(w + px * 2.0), s.height.unwrap_or(h + py * 2.0))
    }

    /// The size of each part of a row: first the ones with their own width, then
    /// what is left, shared by the ones that grow.
    fn widths(&self, inside: f32) -> Vec<(f32, f32)> {
        let gaps = self.style.gap * self.kids.len().saturating_sub(1) as f32;
        let mut left = (inside - gaps).max(0.0);
        let mut out = vec![(0.0, 0.0); self.kids.len()];
        for (k, o) in self.kids.iter().zip(&mut out).filter(|(k, _)| k.style.grow == 0.0) {
            *o = k.wants(left);
            left = (left - o.0).max(0.0);
        }
        let grow: f32 = self.kids.iter().map(|k| k.style.grow).sum();
        for (k, o) in self.kids.iter().zip(&mut out).filter(|(k, _)| k.style.grow > 0.0) {
            // Without a fixed width, a part that grows takes no more than it wants.
            let share = left * k.style.grow / grow;
            *o = (if share <= 4000.0 { share } else { k.wants(share).0 }, k.wants(share).1);
        }
        out
    }

    pub fn draw(&self, scale: f32) -> Result<(Pixmap, Vec<Spot>)> {
        END.set(Some(Instant::now() + TIME));
        let drawn = self.draw_whole(scale);
        let late = late();
        END.set(None);
        if late {
            Err("it takes too long to draw. Does it have too many parts?".into())
        } else {
            drawn
        }
    }

    fn draw_whole(&self, scale: f32) -> Result<(Pixmap, Vec<Spot>)> {
        let (w, h) = self.wants(FREE);
        let (w, h) = (w.min(4000.0), h.min(4000.0));
        let mut p = Pixmap::new((w * scale).ceil().max(1.0) as u32, (h * scale).ceil().max(1.0) as u32).ok_or("the widget is too big")?;
        let mut spots = vec![];
        self.paint(&mut p, scale, [0.0, 0.0, w, h], &mut spots);
        Ok((p, spots))
    }

    fn paint(&self, p: &mut Pixmap, scale: f32, [x, y, w, h]: [f32; 4], spots: &mut Vec<Spot>) {
        if late() {
            return;
        }
        let s = &self.style;
        let to = Transform::from_scale(scale, scale);
        if let Some(c) = s.fill
            && let Some(path) = rounded(x, y, w, h, s.round)
        {
            p.fill_path(&path, &ink(c), FillRule::Winding, to, None);
        }
        if let Some(c) = s.border {
            let half = s.thick / 2.0;
            if let Some(path) = rounded(x + half, y + half, w - s.thick, h - s.thick, (s.round - half).max(0.0)) {
                p.stroke_path(
                    &path,
                    &ink(c),
                    &Stroke {
                        width: s.thick,
                        ..Default::default()
                    },
                    to,
                    None,
                );
            }
        }
        if let (Some(name), Some(r)) = (&s.click, Rect::from_xywh(x * scale, y * scale, w * scale, h * scale)) {
            spots.push((r, name.clone()));
        }
        let [px, py] = s.pad;
        let (x, y, w, h) = (x + px, y + py, (w - px * 2.0).max(0.0), (h - py * 2.0).max(0.0));
        let slack = |a: Align, room: f32| match a {
            Align::Start => 0.0,
            Align::Center => room / 2.0,
            Align::End => room,
        };
        let gaps = s.gap * self.kids.len().saturating_sub(1) as f32;
        match &self.kind {
            Kind::Text(text) => TYPE.with(|t| {
                let lines = lines(t, s, text, w);
                let mut top = y + slack(s.across, h - lines.len() as f32 * s.size * HIGH);
                for line in lines {
                    let mut at = x + slack(s.align, w - t.width(s, &line));
                    for c in line.chars() {
                        let (wide, path) = t.letter(s, c);
                        if let Some(path) = path {
                            let to = Transform::from_scale(s.size, s.size)
                                .post_translate(at, top + s.size * 0.93)
                                .post_scale(scale, scale);
                            p.fill_path(&path, &ink(s.color), FillRule::Winding, to, None);
                        }
                        at += wide * s.size;
                    }
                    top += s.size * HIGH;
                }
            }),
            Kind::Row => {
                let sizes = self.widths(w);
                let mut at = x + slack(s.align, (w - gaps - sizes.iter().map(|k| k.0).sum::<f32>()).max(0.0));
                for (k, (kw, kh)) in self.kids.iter().zip(sizes) {
                    // Things without a height of their own fill the row.
                    let kh = if k.style.height.is_none() && (k.style.fill.is_some() || k.style.border.is_some()) {
                        h
                    } else {
                        kh
                    };
                    k.paint(p, scale, [at, y + slack(s.across, h - kh), kw, kh], spots);
                    at += kw + s.gap;
                }
            }
            Kind::Column => {
                let sizes: Vec<_> = self.kids.iter().map(|k| k.wants(w)).collect();
                let left = (h - gaps - sizes.iter().map(|k| k.1).sum::<f32>()).max(0.0);
                let grow: f32 = self.kids.iter().map(|k| k.style.grow).sum();
                let mut at = y + if grow == 0.0 { slack(s.align, left) } else { 0.0 };
                for (k, (kw, kh)) in self.kids.iter().zip(sizes) {
                    let kh = kh + if grow > 0.0 { left * k.style.grow / grow } else { 0.0 };
                    // Everything is as wide as the column, unless it says otherwise.
                    let kw = if k.style.width.is_some() || s.across != Align::Start { kw.min(w) } else { w };
                    k.paint(p, scale, [x + slack(s.across, w - kw), at, kw, kh], spots);
                    at += kh + s.gap;
                }
            }
            Kind::Stack => {
                for k in &self.kids {
                    let (kw, kh) = k.wants(w);
                    k.paint(p, scale, [x + slack(s.align, w - kw), y + slack(s.across, h - kh), kw, kh], spots);
                }
            }
            Kind::Space => {}
            Kind::Bar(v) => {
                for (c, wide) in [(s.track, w), (s.color, w * v)] {
                    if let Some(path) = rounded(x, y, wide, h, s.round) {
                        p.fill_path(&path, &ink(c), FillRule::Winding, to, None);
                    }
                }
            }
            Kind::Ring(v) => {
                let r = (w.min(h) - s.thick) / 2.0;
                let stroke = Stroke {
                    width: s.thick,
                    line_cap: LineCap::Butt,
                    ..Default::default()
                };
                for (c, part) in [(s.track, 1.0), (s.color, *v)] {
                    if let Some(path) = arc(x + w / 2.0, y + h / 2.0, r, part) {
                        p.stroke_path(&path, &ink(c), &stroke, to, None);
                    }
                }
            }
            Kind::Line(values) => {
                let most = s.most.unwrap_or_else(|| values.iter().copied().fold(0.0, f32::max)).max(f32::MIN_POSITIVE);
                let mut b = PathBuilder::new();
                let half = s.thick / 2.0;
                for (i, v) in values.iter().enumerate() {
                    let at = x + w * i as f32 / (values.len() - 1).max(1) as f32;
                    let up = y + half + (h - s.thick) * (1.0 - (v / most).clamp(0.0, 1.0));
                    if i == 0 { b.move_to(at, up) } else { b.line_to(at, up) }
                }
                if let Some(path) = b.finish() {
                    let stroke = Stroke {
                        width: s.thick,
                        line_join: LineJoin::Round,
                        ..Default::default()
                    };
                    p.stroke_path(&path, &ink(s.color), &stroke, to, None);
                }
            }
        }
    }
}

fn ink(c: Color) -> Paint<'static> {
    let mut paint = Paint {
        anti_alias: true,
        ..Default::default()
    };
    paint.set_color(c);
    paint
}

fn rounded(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<Path> {
    let rect = Rect::from_xywh(x, y, w, h).filter(|_| w > 0.0 && h > 0.0)?;
    let r = r.min(w / 2.0).min(h / 2.0);
    if r <= 0.0 {
        return Some(PathBuilder::from_rect(rect));
    }
    // How far the handles of a curve go to look like a quarter of a circle.
    let k = r * 0.447_715;
    let (a, b) = (x + w, y + h);
    let mut p = PathBuilder::new();
    p.move_to(x + r, y);
    p.line_to(a - r, y);
    p.cubic_to(a - k, y, a, y + k, a, y + r);
    p.line_to(a, b - r);
    p.cubic_to(a, b - k, a - k, b, a - r, b);
    p.line_to(x + r, b);
    p.cubic_to(x + k, b, x, b - k, x, b - r);
    p.line_to(x, y + r);
    p.cubic_to(x, y + k, x + k, y, x + r, y);
    p.close();
    p.finish()
}

/// Part of a circle, from the top and to the right.
fn arc(x: f32, y: f32, r: f32, part: f32) -> Option<Path> {
    if part <= 0.0 || r <= 0.0 {
        return None;
    }
    if part >= 1.0 {
        return PathBuilder::from_circle(x, y, r);
    }
    let steps = (part * 96.0).ceil() as usize;
    let mut b = PathBuilder::new();
    for i in 0..=steps {
        let a = std::f32::consts::TAU * part * i as f32 / steps as f32;
        let (px, py) = (x + r * a.sin(), y - r * a.cos());
        if i == 0 { b.move_to(px, py) } else { b.line_to(px, py) }
    }
    b.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(t: &str, size: f32) -> Node {
        Node::new(Kind::Text(t.into()), Style { size, ..Default::default() })
    }

    #[test]
    fn a_clock_does_not_shake() {
        assert_eq!(text("11:11", 40.0).wants(500.0), text("08:58", 40.0).wants(500.0));
    }

    #[test]
    fn a_part_that_grows_takes_what_is_left() {
        let style = Style {
            width: Some(200.0),
            pad: [10.0, 5.0],
            gap: 10.0,
            ..Default::default()
        };
        let mut row = Node::new(Kind::Row, style);
        row.kids = vec![
            Node::new(
                Kind::Bar(0.5),
                Style {
                    grow: 1.0,
                    ..Default::default()
                },
            ),
            Node::new(
                Kind::Space,
                Style {
                    width: Some(30.0),
                    ..Default::default()
                },
            ),
        ];
        assert_eq!(row.widths(180.0).iter().map(|k| k.0).collect::<Vec<_>>(), [140.0, 30.0]);
        assert_eq!(row.wants(1000.0), (200.0, 18.0));
    }

    #[test]
    fn long_text_is_cut_or_broken_to_fit() {
        TYPE.with(|t| {
            let s = Style::default();
            let cut = lines(t, &s, "A very long name for a small place", 100.0);
            assert!(cut.len() == 1 && cut[0].ends_with('…') && t.width(&s, &cut[0]) <= 100.0);
            let broken = lines(t, &Style { wrap: true, ..s.clone() }, "A very long name for a small place", 100.0);
            assert!(broken.len() > 1 && broken.iter().all(|l| t.width(&s, l) <= 100.5));
        });
    }

    #[test]
    fn a_wrong_style_says_what_is_possible() {
        let map = Map::from([("colour".into(), "#fff".into())]);
        assert!(Style::read(&map).unwrap_err().to_string().contains("color"));
        assert!(Style::read(&Map::from([("fill".into(), "red".into())])).is_err());
        assert!(Style::read(&Map::from([("fill".into(), "#ñ12345".into())])).is_err());
    }
}
