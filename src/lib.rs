//! SigmaOS-drawing — Pinta-style drawing canvas engine.
//!
//! Vector object model (honest scope — no raster pipeline): layers with
//! visibility/opacity, shape objects (stroke/line/rect/ellipse/text),
//! clone-based undo history, and SVG export. Inspired by Pinta's layer +
//! tool model, implemented headless for CLI and embedding.
//!
//! Object model is vector-only: strokes are polylines, shapes are geometric
//! primitives. `fill` is a filled primitive, not a raster flood fill.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

use std::fmt;
use std::fs;
use std::path::Path;

/// Errors raised by the drawing engine.
#[derive(Debug, Clone, PartialEq)]
pub enum DrawError {
    /// I/O failure.
    Io(String),
    /// Invalid color string (must be `#rrggbb` or `#rgb`).
    BadColor(String),
    /// Invalid geometry (negative size, NaN coords).
    BadGeometry(String),
    /// Layer index out of range.
    NoLayer(usize),
    /// Nothing to undo.
    NothingToUndo,
    /// Canvas empty (no layers).
    EmptyCanvas,
}

impl fmt::Display for DrawError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DrawError::Io(m) => write!(f, "io: {m}"),
            DrawError::BadColor(c) => write!(f, "bad color: {c} (want #rrggbb)"),
            DrawError::BadGeometry(m) => write!(f, "bad geometry: {m}"),
            DrawError::NoLayer(i) => write!(f, "no layer {i}"),
            DrawError::NothingToUndo => write!(f, "nothing to undo"),
            DrawError::EmptyCanvas => write!(f, "canvas has no layers"),
        }
    }
}

impl std::error::Error for DrawError {}

/// A color as `#rrggbb`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Color(pub String);

impl Color {
    /// Black.
    pub fn black() -> Self {
        Self("#000000".into())
    }
    /// White.
    pub fn white() -> Self {
        Self("#ffffff".into())
    }
    /// Parse and normalize `#rgb`/`#rrggbb` → `#rrggbb`.
    pub fn parse(s: &str) -> Result<Self, DrawError> {
        let t = s.trim();
        let hex = t.strip_prefix('#').unwrap_or(t).to_lowercase();
        let expanded = match hex.len() {
            3 => hex.chars().map(|c| format!("{c}{c}")).collect::<String>(),
            6 => hex,
            _ => return Err(DrawError::BadColor(s.to_string())),
        };
        if !expanded.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(DrawError::BadColor(s.to_string()));
        }
        Ok(Self(format!("#{expanded}")))
    }
}

/// 2D point.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    /// X coordinate.
    pub x: f64,
    /// Y coordinate.
    pub y: f64,
}

/// Axis-aligned rectangle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    /// Left edge.
    pub x: f64,
    /// Top edge.
    pub y: f64,
    /// Width (must be ≥ 0).
    pub w: f64,
    /// Height (must be ≥ 0).
    pub h: f64,
}

impl Rect {
    fn check(&self) -> Result<(), DrawError> {
        if ![self.x, self.y, self.w, self.h]
            .iter()
            .all(|v| v.is_finite())
        {
            return Err(DrawError::BadGeometry("non-finite coordinate".into()));
        }
        if self.w < 0.0 || self.h < 0.0 {
            return Err(DrawError::BadGeometry("negative size".into()));
        }
        Ok(())
    }
}

/// A drawable object on a layer.
#[derive(Debug, Clone, PartialEq)]
pub enum Object {
    /// Freehand polyline stroke.
    Stroke {
        /// Polyline points (≥2).
        points: Vec<Point>,
        /// Stroke color.
        color: Color,
        /// Stroke width in px.
        width: f64,
    },
    /// Straight line segment.
    Line {
        /// Start point.
        from: Point,
        /// End point.
        to: Point,
        /// Stroke color.
        color: Color,
        /// Stroke width in px.
        width: f64,
    },
    /// Rectangle (filled or stroked).
    Rect {
        /// Bounds.
        rect: Rect,
        /// Optional fill color.
        fill: Option<Color>,
        /// Optional stroke color.
        stroke: Option<Color>,
        /// Stroke width when stroked.
        width: f64,
    },
    /// Ellipse inscribed in bounds.
    Ellipse {
        /// Bounding rect.
        rect: Rect,
        /// Optional fill color.
        fill: Option<Color>,
        /// Optional stroke color.
        stroke: Option<Color>,
        /// Stroke width when stroked.
        width: f64,
    },
    /// Text label.
    Text {
        /// Baseline origin.
        at: Point,
        /// Content.
        content: String,
        /// Font size px.
        size: f64,
        /// Color.
        color: Color,
    },
}

impl Object {
    /// Rough bounding box for stats/hit-testing.
    pub fn bounds(&self) -> Option<Rect> {
        match self {
            Object::Stroke { points, .. } => {
                let xs: Vec<f64> = points.iter().map(|p| p.x).collect();
                let ys: Vec<f64> = points.iter().map(|p| p.y).collect();
                if xs.is_empty() {
                    return None;
                }
                Some(Rect {
                    x: xs.iter().cloned().fold(f64::INFINITY, f64::min),
                    y: ys.iter().cloned().fold(f64::INFINITY, f64::min),
                    w: xs.iter().cloned().fold(f64::NEG_INFINITY, f64::max)
                        - xs.iter().cloned().fold(f64::INFINITY, f64::min),
                    h: ys.iter().cloned().fold(f64::NEG_INFINITY, f64::max)
                        - ys.iter().cloned().fold(f64::INFINITY, f64::min),
                })
            }
            Object::Line { from, to, .. } => Some(Rect {
                x: from.x.min(to.x),
                y: from.y.min(to.y),
                w: (from.x - to.x).abs(),
                h: (from.y - to.y).abs(),
            }),
            Object::Rect { rect, .. } | Object::Ellipse { rect, .. } => Some(*rect),
            Object::Text { at, .. } => Some(Rect {
                x: at.x,
                y: at.y,
                w: 0.0,
                h: 0.0,
            }),
        }
    }
}

/// A canvas layer.
#[derive(Debug, Clone, PartialEq)]
pub struct Layer {
    /// Layer name.
    pub name: String,
    /// Whether the layer renders.
    pub visible: bool,
    /// Opacity 0.0–1.0.
    pub opacity: f64,
    /// Objects in draw order.
    pub objects: Vec<Object>,
}

impl Layer {
    /// New visible layer.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            visible: true,
            opacity: 1.0,
            objects: Vec::new(),
        }
    }
}

/// A drawing canvas.
#[derive(Debug, Clone)]
pub struct Canvas {
    /// Width px.
    pub width: u32,
    /// Height px.
    pub height: u32,
    /// Layers bottom→top.
    pub layers: Vec<Layer>,
    /// Index of the active (edit) layer.
    pub active: usize,
    /// Undo stack (canvas snapshots before each mutation).
    history: Vec<Canvas>,
}

impl Canvas {
    /// New canvas with one "Background" layer.
    pub fn new(width: u32, height: u32) -> Result<Self, DrawError> {
        if width == 0 || height == 0 || width > 16384 || height > 16384 {
            return Err(DrawError::BadGeometry(format!(
                "bad size {width}x{height} (1..=16384)"
            )));
        }
        Ok(Self {
            width,
            height,
            layers: vec![Layer::new("Background")],
            active: 0,
            history: Vec::new(),
        })
    }

    /// Snapshot current state onto the undo stack.
    fn checkpoint(&mut self) {
        self.history.push(Self {
            width: self.width,
            height: self.height,
            layers: self.layers.clone(),
            active: self.active,
            history: Vec::new(),
        });
    }

    /// Undo the last mutation.
    pub fn undo(&mut self) -> Result<(), DrawError> {
        match self.history.pop() {
            Some(prev) => {
                self.width = prev.width;
                self.height = prev.height;
                self.layers = prev.layers;
                self.active = prev.active;
                Ok(())
            }
            None => Err(DrawError::NothingToUndo),
        }
    }

    /// Remove the most recently added object (active layer, else last
    /// non-empty layer). CLI-friendly undo that persists across invocations
    /// since it mutates the document itself.
    pub fn pop_last_object(&mut self) -> Result<Object, DrawError> {
        // prefer active layer, else scan from top
        let order: Vec<usize> = {
            let mut v = vec![self.active];
            v.extend((0..self.layers.len()).rev());
            v
        };
        for idx in order {
            if let Some(l) = self.layers.get_mut(idx) {
                if let Some(o) = l.objects.pop() {
                    return Ok(o);
                }
            }
        }
        Err(DrawError::BadGeometry("no objects to remove".into()))
    }

    /// Number of undoable steps.
    pub fn undo_depth(&self) -> usize {
        self.history.len()
    }

    /// Active layer (mutable).
    pub fn layer_mut(&mut self) -> Result<&mut Layer, DrawError> {
        self.layers
            .get_mut(self.active)
            .ok_or(DrawError::NoLayer(self.active))
    }

    /// Active layer (immutable).
    pub fn layer(&self) -> Result<&Layer, DrawError> {
        self.layers
            .get(self.active)
            .ok_or(DrawError::NoLayer(self.active))
    }

    /// Add an object to the active layer (records undo).
    pub fn add(&mut self, obj: Object) -> Result<(), DrawError> {
        self.checkpoint();
        self.layer_mut()?.objects.push(obj);
        Ok(())
    }

    /// Add a new layer above all others and make it active.
    pub fn add_layer(&mut self, name: impl Into<String>) -> Result<usize, DrawError> {
        self.checkpoint();
        self.layers.push(Layer::new(name));
        self.active = self.layers.len() - 1;
        Ok(self.active)
    }

    /// Remove a layer by index (cannot remove the last one).
    pub fn remove_layer(&mut self, idx: usize) -> Result<(), DrawError> {
        if self.layers.len() <= 1 {
            return Err(DrawError::BadGeometry("cannot remove last layer".into()));
        }
        if idx >= self.layers.len() {
            return Err(DrawError::NoLayer(idx));
        }
        self.checkpoint();
        self.layers.remove(idx);
        if self.active >= self.layers.len() {
            self.active = self.layers.len() - 1;
        }
        Ok(())
    }

    /// Select the active layer.
    pub fn select_layer(&mut self, idx: usize) -> Result<(), DrawError> {
        if idx >= self.layers.len() {
            return Err(DrawError::NoLayer(idx));
        }
        self.active = idx;
        Ok(())
    }

    /// Set layer visibility.
    pub fn set_visible(&mut self, idx: usize, visible: bool) -> Result<(), DrawError> {
        let l = self.layers.get_mut(idx).ok_or(DrawError::NoLayer(idx))?;
        l.visible = visible;
        Ok(())
    }

    /// Clear all objects on a layer.
    pub fn clear_layer(&mut self, idx: usize) -> Result<(), DrawError> {
        self.checkpoint();
        let l = self.layers.get_mut(idx).ok_or(DrawError::NoLayer(idx))?;
        l.objects.clear();
        Ok(())
    }

    /// Total object count across visible layers.
    pub fn object_count(&self) -> usize {
        self.layers
            .iter()
            .filter(|l| l.visible)
            .map(|l| l.objects.len())
            .sum()
    }

    /// Render to an SVG document string.
    pub fn to_svg(&self) -> String {
        let mut s = String::with_capacity(4096);
        s.push_str(&format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{}\" height=\"{}\" viewBox=\"0 0 {} {}\">\n",
            self.width, self.height, self.width, self.height
        ));
        s.push_str("<rect width=\"100%\" height=\"100%\" fill=\"#ffffff\"/>\n");
        for layer in &self.layers {
            if !layer.visible {
                continue;
            }
            s.push_str(&format!(
                "<g id=\"layer-{}\" opacity=\"{}\">\n",
                xml_escape(&layer.name),
                layer.opacity
            ));
            for obj in &layer.objects {
                render_object(&mut s, obj);
            }
            s.push_str("</g>\n");
        }
        s.push_str("</svg>\n");
        s
    }

    /// Save canvas as SVG to `path`.
    pub fn save_svg(&self, path: &Path) -> Result<(), DrawError> {
        if self.layers.is_empty() {
            return Err(DrawError::EmptyCanvas);
        }
        fs::write(path, self.to_svg())
            .map_err(|e| DrawError::Io(format!("{}: {e}", path.display())))
    }
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn num(v: f64) -> String {
    // trim trailing zeros for compact SVG
    let s = format!("{v:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

fn render_object(s: &mut String, obj: &Object) {
    match obj {
        Object::Stroke {
            points,
            color,
            width,
        } => {
            if points.len() < 2 {
                return;
            }
            let d: Vec<String> = points
                .iter()
                .map(|p| format!("{} {}", num(p.x), num(p.y)))
                .collect();
            s.push_str(&format!(
                "<polyline points=\"{}\" fill=\"none\" stroke=\"{}\" stroke-width=\"{}\" stroke-linecap=\"round\" stroke-linejoin=\"round\"/>\n",
                d.join(" "),
                color.0,
                num(*width)
            ));
        }
        Object::Line {
            from,
            to,
            color,
            width,
        } => {
            s.push_str(&format!(
                "<line x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\" stroke=\"{}\" stroke-width=\"{}\"/>\n",
                num(from.x),
                num(from.y),
                num(to.x),
                num(to.y),
                color.0,
                num(*width)
            ));
        }
        Object::Rect {
            rect,
            fill,
            stroke,
            width,
        } => {
            render_shape(s, "rect", rect, fill, stroke, *width);
        }
        Object::Ellipse {
            rect,
            fill,
            stroke,
            width,
        } => {
            render_shape(s, "ellipse", rect, fill, stroke, *width);
        }
        Object::Text {
            at,
            content,
            size,
            color,
        } => {
            s.push_str(&format!(
                "<text x=\"{}\" y=\"{}\" font-size=\"{}\" fill=\"{}\">{}</text>\n",
                num(at.x),
                num(at.y),
                num(*size),
                color.0,
                xml_escape(content)
            ));
        }
    }
}

fn render_shape(
    s: &mut String,
    tag: &str,
    rect: &Rect,
    fill: &Option<Color>,
    stroke: &Option<Color>,
    width: f64,
) {
    let (geo, extra) = if tag == "rect" {
        (
            format!(
                "x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\"",
                num(rect.x),
                num(rect.y),
                num(rect.w),
                num(rect.h)
            ),
            String::new(),
        )
    } else {
        (
            format!(
                "cx=\"{}\" cy=\"{}\" rx=\"{}\" ry=\"{}\"",
                num(rect.x + rect.w / 2.0),
                num(rect.y + rect.h / 2.0),
                num(rect.w / 2.0),
                num(rect.h / 2.0)
            ),
            String::new(),
        )
    };
    let _ = extra;
    let fill_attr = fill
        .as_ref()
        .map(|c| format!("fill=\"{}\"", c.0))
        .unwrap_or_else(|| "fill=\"none\"".into());
    let stroke_attr = stroke
        .as_ref()
        .map(|c| format!("stroke=\"{}\" stroke-width=\"{}\"", c.0, num(width)))
        .unwrap_or_default();
    s.push_str(&format!("<{tag} {geo} {fill_attr} {stroke_attr}/>\n"));
}

// ── convenience constructors ──────────────────────────────────────────────

/// Parse `x,y` coordinate pair.
pub fn point(s: &str) -> Result<Point, DrawError> {
    let (x, y) = s
        .split_once(',')
        .ok_or_else(|| DrawError::BadGeometry(format!("want x,y got {s}")))?;
    Ok(Point {
        x: x.trim()
            .parse()
            .map_err(|_| DrawError::BadGeometry(format!("bad x: {s}")))?,
        y: y.trim()
            .parse()
            .map_err(|_| DrawError::BadGeometry(format!("bad y: {s}")))?,
    })
}

/// Parse `x,y,w,h` rect spec.
pub fn rect(s: &str) -> Result<Rect, DrawError> {
    let parts: Vec<&str> = s.split(',').collect();
    if parts.len() != 4 {
        return Err(DrawError::BadGeometry(format!("want x,y,w,h got {s}")));
    }
    let r = Rect {
        x: parts[0]
            .trim()
            .parse()
            .map_err(|_| DrawError::BadGeometry(format!("bad x: {s}")))?,
        y: parts[1]
            .trim()
            .parse()
            .map_err(|_| DrawError::BadGeometry(format!("bad y: {s}")))?,
        w: parts[2]
            .trim()
            .parse()
            .map_err(|_| DrawError::BadGeometry(format!("bad w: {s}")))?,
        h: parts[3]
            .trim()
            .parse()
            .map_err(|_| DrawError::BadGeometry(format!("bad h: {s}")))?,
    };
    r.check()?;
    Ok(r)
}

/// Convenience: stroke object from point list string "x1,y1 x2,y2 ...".
pub fn stroke(points_spec: &str, color: &str, width: f64) -> Result<Object, DrawError> {
    let pts: Result<Vec<Point>, DrawError> = points_spec.split_whitespace().map(point).collect();
    let points = pts?;
    if points.len() < 2 {
        return Err(DrawError::BadGeometry("stroke needs ≥2 points".into()));
    }
    if !(width.is_finite() && width > 0.0) {
        return Err(DrawError::BadGeometry("stroke width must be > 0".into()));
    }
    Ok(Object::Stroke {
        points,
        color: Color::parse(color)?,
        width,
    })
}

/// Convenience: line object.
pub fn line(from: &str, to: &str, color: &str, width: f64) -> Result<Object, DrawError> {
    if !(width.is_finite() && width > 0.0) {
        return Err(DrawError::BadGeometry("line width must be > 0".into()));
    }
    Ok(Object::Line {
        from: point(from)?,
        to: point(to)?,
        color: Color::parse(color)?,
        width,
    })
}

/// Convenience: rect/ellipse object.
pub fn shape(
    kind: &str,
    rect_spec: &str,
    fill: Option<&str>,
    stroke_c: Option<&str>,
    width: f64,
) -> Result<Object, DrawError> {
    let r = rect(rect_spec)?;
    let fill = fill.map(Color::parse).transpose()?;
    let stroke_c = stroke_c.map(Color::parse).transpose()?;
    if fill.is_none() && stroke_c.is_none() {
        return Err(DrawError::BadGeometry("shape needs fill or stroke".into()));
    }
    match kind {
        "rect" => Ok(Object::Rect {
            rect: r,
            fill,
            stroke: stroke_c,
            width,
        }),
        "ellipse" => Ok(Object::Ellipse {
            rect: r,
            fill,
            stroke: stroke_c,
            width,
        }),
        _ => Err(DrawError::BadGeometry(format!("unknown shape: {kind}"))),
    }
}

/// Convenience: text object.
pub fn text(at: &str, content: &str, size: f64, color: &str) -> Result<Object, DrawError> {
    if !(size.is_finite() && size > 0.0) {
        return Err(DrawError::BadGeometry("font size must be > 0".into()));
    }
    Ok(Object::Text {
        at: point(at)?,
        content: content.to_string(),
        size,
        color: Color::parse(color)?,
    })
}

// ── .sdwg serialization ────────────────────────────────────────────────────
//
// Line-based text format (no serde dep):
//   SDWG1
//   canvas <w> <h>
//   layer <name> visible=<0|1> opacity=<f> active=<0|1>
//   obj <type> <field>=<value> ...
// Strings are double-quoted with \" and \\ escapes.

fn q(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

/// Quote-aware tokenizer: splits on whitespace but keeps "..." (with \"
/// escapes) as single tokens, preserving the quotes for unq().
fn tokenize(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut chars = line.chars().peekable();
    let mut in_quote = false;
    while let Some(c) = chars.next() {
        match c {
            '\\' if in_quote => {
                cur.push(c);
                if let Some(n) = chars.next() {
                    cur.push(n);
                }
            }
            '"' => {
                in_quote = !in_quote;
                cur.push(c);
            }
            c if c.is_whitespace() && !in_quote => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            _ => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn unq(s: &str) -> Result<String, DrawError> {
    let t = s.trim();
    if !t.starts_with('"') || !t.ends_with('"') || t.len() < 2 {
        return Err(DrawError::BadGeometry(format!("bad quoted string: {t}")));
    }
    let inner = &t[1..t.len() - 1];
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some(other) => out.push(other),
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    Ok(out)
}

/// Serialize canvas to .sdwg text.
pub fn to_sdwg(c: &Canvas) -> String {
    let mut s = String::with_capacity(2048);
    s.push_str("SDWG1\n");
    s.push_str(&format!("canvas {} {}\n", c.width, c.height));
    for (i, l) in c.layers.iter().enumerate() {
        s.push_str(&format!(
            "layer {} visible={} opacity={} active={}\n",
            q(&l.name),
            if l.visible { 1 } else { 0 },
            l.opacity,
            if i == c.active { 1 } else { 0 }
        ));
        for o in &l.objects {
            s.push_str("obj ");
            match o {
                Object::Stroke {
                    points,
                    color,
                    width,
                } => {
                    let pts: Vec<String> =
                        points.iter().map(|p| format!("{},{}", p.x, p.y)).collect();
                    s.push_str(&format!(
                        "stroke points={} color={} width={}\n",
                        q(&pts.join(" ")),
                        color.0,
                        width
                    ));
                }
                Object::Line {
                    from,
                    to,
                    color,
                    width,
                } => {
                    s.push_str(&format!(
                        "line from={},{} to={},{} color={} width={}\n",
                        from.x, from.y, to.x, to.y, color.0, width
                    ));
                }
                Object::Rect {
                    rect,
                    fill,
                    stroke,
                    width,
                } => {
                    s.push_str(&format!(
                        "rect x={} y={} w={} h={} fill={} stroke={} width={}\n",
                        rect.x,
                        rect.y,
                        rect.w,
                        rect.h,
                        opt_color(fill),
                        opt_color(stroke),
                        width
                    ));
                }
                Object::Ellipse {
                    rect,
                    fill,
                    stroke,
                    width,
                } => {
                    s.push_str(&format!(
                        "ellipse x={} y={} w={} h={} fill={} stroke={} width={}\n",
                        rect.x,
                        rect.y,
                        rect.w,
                        rect.h,
                        opt_color(fill),
                        opt_color(stroke),
                        width
                    ));
                }
                Object::Text {
                    at,
                    content,
                    size,
                    color,
                } => {
                    s.push_str(&format!(
                        "text at={},{} content={} size={} color={}\n",
                        at.x,
                        at.y,
                        q(content),
                        size,
                        color.0
                    ));
                }
            }
        }
    }
    s.push_str("end\n");
    s
}

fn opt_color(c: &Option<Color>) -> String {
    c.as_ref()
        .map(|c| c.0.clone())
        .unwrap_or_else(|| "none".into())
}

fn parse_color_field(v: &str) -> Result<Option<Color>, DrawError> {
    if v == "none" {
        Ok(None)
    } else {
        Color::parse(v).map(Some)
    }
}

/// Load a .sdwg document.
pub fn from_sdwg(text: &str) -> Result<Canvas, DrawError> {
    let mut lines = text.lines();
    match lines.next() {
        Some("SDWG1") => {}
        _ => return Err(DrawError::BadGeometry("not an SDWG1 document".into())),
    }
    let mut canvas: Option<Canvas> = None;
    let mut cur_layer: Option<usize> = None;
    let mut seen_layer = false;
    for raw in lines {
        let line = raw.trim();
        if line.is_empty() || line == "end" {
            continue;
        }
        let toks = tokenize(line);
        let mut it = toks.iter();
        match it.next().map(|s| s.as_str()) {
            Some("canvas") => {
                let w: u32 = it
                    .next()
                    .and_then(|v| v.parse().ok())
                    .ok_or_else(|| DrawError::BadGeometry("bad canvas width".into()))?;
                let h: u32 = it
                    .next()
                    .and_then(|v| v.parse().ok())
                    .ok_or_else(|| DrawError::BadGeometry("bad canvas height".into()))?;
                canvas = Some(Canvas::new(w, h)?);
            }
            Some("layer") => {
                let c = canvas.as_mut().ok_or(DrawError::EmptyCanvas)?;
                // Canvas::new seeds a "Background" layer — replace it with the
                // document's own layer list on first layer line.
                if !seen_layer {
                    c.layers.clear();
                    seen_layer = true;
                }
                let name_tok = it
                    .next()
                    .ok_or(DrawError::BadGeometry("layer missing name".into()))?;
                let name = unq(name_tok)?;
                let mut visible = true;
                let mut opacity = 1.0;
                let mut active = false;
                for kv in it {
                    if let Some((k, v)) = kv.split_once('=') {
                        match k {
                            "visible" => visible = v == "1",
                            "opacity" => opacity = v.parse().unwrap_or(1.0),
                            "active" => active = v == "1",
                            _ => {}
                        }
                    }
                }
                c.layers.push(Layer {
                    name,
                    visible,
                    opacity,
                    objects: Vec::new(),
                });
                if active {
                    c.active = c.layers.len() - 1;
                }
                cur_layer = Some(c.layers.len() - 1);
            }
            Some("obj") => {
                let c = canvas.as_mut().ok_or(DrawError::EmptyCanvas)?;
                let li = cur_layer.ok_or(DrawError::BadGeometry("obj before layer".into()))?;
                let obj = parse_obj(line)?;
                c.layers
                    .get_mut(li)
                    .ok_or(DrawError::NoLayer(li))?
                    .objects
                    .push(obj);
            }
            _ => {}
        }
    }
    canvas.ok_or(DrawError::BadGeometry("empty SDWG document".into()))
}

fn kv<'a>(fields: &'a [(String, String)], key: &str) -> Result<&'a str, DrawError> {
    fields
        .iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.as_str())
        .ok_or_else(|| DrawError::BadGeometry(format!("obj missing {key}")))
}

fn f64f(v: &str) -> Result<f64, DrawError> {
    v.parse()
        .map_err(|_| DrawError::BadGeometry(format!("bad number: {v}")))
}

fn parse_obj(line: &str) -> Result<Object, DrawError> {
    // line: "obj <type> k=v k=v ..." — type is a bare token, fields have =
    let rest = line.strip_prefix("obj ").unwrap_or(line);
    let toks = tokenize(rest);
    let mut it = toks.iter();
    let ty = it
        .next()
        .ok_or(DrawError::BadGeometry("obj missing type".into()))?;
    let fields: Vec<(String, String)> = it
        .filter_map(|kv| {
            kv.split_once('=')
                .map(|(k, v)| (k.to_string(), v.to_string()))
        })
        .collect();
    let col = |k: &str| -> Result<Color, DrawError> { Color::parse(kv(&fields, k)?) };
    let width = |k: &str| f64f(kv(&fields, k)?);
    match ty.as_str() {
        "stroke" => {
            let pts_tok = unq(kv(&fields, "points")?)?;
            let points: Result<Vec<Point>, DrawError> =
                pts_tok.split_whitespace().map(point).collect();
            Ok(Object::Stroke {
                points: points?,
                color: col("color")?,
                width: width("width")?,
            })
        }
        "line" => {
            let from = kv(&fields, "from")?;
            let to = kv(&fields, "to")?;
            let (fx, fy) = from
                .split_once(',')
                .ok_or(DrawError::BadGeometry("bad from".into()))?;
            let (tx, ty2) = to
                .split_once(',')
                .ok_or(DrawError::BadGeometry("bad to".into()))?;
            Ok(Object::Line {
                from: Point {
                    x: fx
                        .parse()
                        .map_err(|_| DrawError::BadGeometry("bad fx".into()))?,
                    y: fy
                        .parse()
                        .map_err(|_| DrawError::BadGeometry("bad fy".into()))?,
                },
                to: Point {
                    x: tx
                        .parse()
                        .map_err(|_| DrawError::BadGeometry("bad tx".into()))?,
                    y: ty2
                        .parse()
                        .map_err(|_| DrawError::BadGeometry("bad ty".into()))?,
                },
                color: col("color")?,
                width: width("width")?,
            })
        }
        "rect" | "ellipse" => {
            let r = Rect {
                x: f64f(kv(&fields, "x")?)?,
                y: f64f(kv(&fields, "y")?)?,
                w: f64f(kv(&fields, "w")?)?,
                h: f64f(kv(&fields, "h")?)?,
            };
            r.check()?;
            let fill = parse_color_field(kv(&fields, "fill")?)?;
            let stroke = parse_color_field(kv(&fields, "stroke")?)?;
            let w = width("width")?;
            if ty == "rect" {
                Ok(Object::Rect {
                    rect: r,
                    fill,
                    stroke,
                    width: w,
                })
            } else {
                Ok(Object::Ellipse {
                    rect: r,
                    fill,
                    stroke,
                    width: w,
                })
            }
        }
        "text" => {
            let at = kv(&fields, "at")?;
            let (ax, ay) = at
                .split_once(',')
                .ok_or(DrawError::BadGeometry("bad at".into()))?;
            Ok(Object::Text {
                at: Point {
                    x: ax
                        .parse()
                        .map_err(|_| DrawError::BadGeometry("bad ax".into()))?,
                    y: ay
                        .parse()
                        .map_err(|_| DrawError::BadGeometry("bad ay".into()))?,
                },
                content: unq(kv(&fields, "content")?)?,
                size: f64f(kv(&fields, "size")?)?,
                color: col("color")?,
            })
        }
        other => Err(DrawError::BadGeometry(format!("unknown obj type: {other}"))),
    }
}

/// Save canvas to .sdwg file.
pub fn save_sdwg(c: &Canvas, path: &Path) -> Result<(), DrawError> {
    fs::write(path, to_sdwg(c)).map_err(|e| DrawError::Io(format!("{}: {e}", path.display())))
}

/// Load canvas from .sdwg file.
pub fn load_sdwg(path: &Path) -> Result<Canvas, DrawError> {
    let text =
        fs::read_to_string(path).map_err(|e| DrawError::Io(format!("{}: {e}", path.display())))?;
    from_sdwg(&text)
}
