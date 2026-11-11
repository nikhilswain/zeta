// SPDX-License-Identifier: GPL-3.0-or-later
//! Screenshot markup: arrows, boxes, pen and highlighter strokes and
//! pixelated areas drawn over a picture, and the result as PNG or DIB.

use tiny_skia::{
    Color, FillRule, LineCap, LineJoin, Paint, PathBuilder, Pixmap, Rect, Stroke, Transform,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Arrow,
    Rect,
    Pen,
    Marker,
    Pixelate,
}

impl Tool {
    pub const ALL: [Tool; 5] = [
        Tool::Arrow,
        Tool::Rect,
        Tool::Pen,
        Tool::Marker,
        Tool::Pixelate,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Tool::Arrow => "Arrow",
            Tool::Rect => "Box",
            Tool::Pen => "Pen",
            Tool::Marker => "Marker",
            Tool::Pixelate => "Pixelate",
        }
    }

    /// Strokes follow the pointer; the others span from press to release.
    fn freehand(self) -> bool {
        matches!(self, Tool::Pen | Tool::Marker)
    }
}

/// Red, yellow, green, blue, near black.
pub const COLORS: [[u8; 3]; 5] = [
    [229, 57, 53],
    [253, 216, 53],
    [67, 160, 71],
    [30, 136, 229],
    [24, 24, 24],
];

#[derive(Debug, Clone, PartialEq)]
pub struct Mark {
    pub tool: Tool,
    pub color: [u8; 3],
    pub points: Vec<(f32, f32)>,
}

impl Mark {
    fn span(&self) -> Option<((f32, f32), (f32, f32))> {
        Some((*self.points.first()?, *self.points.last()?))
    }

    /// Big enough to keep: a click without a drag draws nothing.
    fn visible(&self) -> bool {
        let Some(((x0, y0), (x1, y1))) = self.span() else {
            return false;
        };
        if self.tool.freehand() {
            return self.points.len() > 1;
        }
        (x1 - x0).abs() >= 3.0 || (y1 - y0).abs() >= 3.0
    }
}

pub struct Canvas {
    base: Pixmap,
    marks: Vec<Mark>,
    committed: Pixmap,
    view: Pixmap,
    current: Option<Mark>,
    line: f32,
    /// The mark being drawn moved since the view was last drawn.
    stale: bool,
}

/// The pen's width for a picture this size: thin on small crops, bolder on
/// whole screens.
fn line_width(width: u32, height: u32) -> f32 {
    (width.min(height) as f32 / 160.0).clamp(3.0, 10.0)
}

impl Canvas {
    /// From top-down RGBA rows; the picture is treated as opaque.
    pub fn new(rgba: &[u8], width: u32, height: u32) -> Option<Canvas> {
        if rgba.len() != width as usize * height as usize * 4 {
            return None;
        }
        let mut base = Pixmap::new(width, height)?;
        for (out, pixel) in base
            .data_mut()
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(rgba.as_chunks::<4>().0)
        {
            *out = [pixel[0], pixel[1], pixel[2], 255];
        }
        Some(Canvas {
            committed: base.clone(),
            view: base.clone(),
            base,
            marks: Vec::new(),
            current: None,
            line: line_width(width, height),
            stale: false,
        })
    }

    pub fn width(&self) -> u32 {
        self.base.width()
    }

    pub fn height(&self) -> u32 {
        self.base.height()
    }

    /// The picture with every mark, as RGBA rows (opaque, so premultiplied
    /// and straight alpha agree).
    pub fn pixels(&mut self) -> &[u8] {
        if self.stale {
            self.redraw_view();
        }
        self.view.data()
    }

    pub fn marks(&self) -> usize {
        self.marks.len()
    }

    pub fn can_undo(&self) -> bool {
        !self.marks.is_empty()
    }

    pub fn begin(&mut self, tool: Tool, color: [u8; 3], x: f32, y: f32) {
        self.current = Some(Mark {
            tool,
            color,
            points: vec![(x, y)],
        });
        self.redraw_view();
    }

    /// Move the mark being drawn; cheap, as the view is drawn again only
    /// when `pixels` is next asked for.
    pub fn extend(&mut self, x: f32, y: f32) {
        let Some(mark) = self.current.as_mut() else {
            return;
        };
        if mark.tool.freehand() {
            // Points closer than a pixel only add jitter.
            let near = mark
                .points
                .last()
                .is_some_and(|&(lx, ly)| (lx - x).abs() < 1.0 && (ly - y).abs() < 1.0);
            if near {
                return;
            }
            mark.points.push((x, y));
        } else if mark.points.len() < 2 {
            mark.points.push((x, y));
        } else if let Some(last) = mark.points.last_mut() {
            *last = (x, y);
        }
        self.stale = true;
    }

    pub fn end(&mut self) {
        if let Some(mark) = self.current.take().filter(Mark::visible) {
            draw(&mut self.committed, &mark, self.line);
            self.marks.push(mark);
        }
        self.redraw_view();
    }

    pub fn undo(&mut self) -> bool {
        if self.marks.pop().is_none() {
            return false;
        }
        self.committed = self.base.clone();
        for mark in &self.marks {
            draw(&mut self.committed, mark, self.line);
        }
        self.redraw_view();
        true
    }

    fn redraw_view(&mut self) {
        self.stale = false;
        self.view.data_mut().copy_from_slice(self.committed.data());
        if let Some(mark) = &self.current {
            draw(&mut self.view, mark, self.line);
        }
    }

    pub fn png(&self) -> Option<Vec<u8>> {
        let mut out = std::io::Cursor::new(Vec::new());
        image::write_buffer_with_format(
            &mut out,
            self.view.data(),
            self.width(),
            self.height(),
            image::ExtendedColorType::Rgba8,
            image::ImageFormat::Png,
        )
        .ok()?;
        Some(out.into_inner())
    }

    /// A bottom-up 32-bit `CF_DIB`: the header, then BGRA rows.
    pub fn dib(&self) -> Vec<u8> {
        let (width, height) = (self.width() as usize, self.height() as usize);
        let mut out = Vec::with_capacity(40 + width * height * 4);
        let size = (width * height * 4) as u32;
        for field in [40u32, width as u32, height as u32] {
            out.extend_from_slice(&field.to_le_bytes());
        }
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&32u16.to_le_bytes());
        for field in [0u32, size, 0, 0, 0, 0] {
            out.extend_from_slice(&field.to_le_bytes());
        }
        let data = self.view.data();
        for row in (0..height).rev() {
            for pixel in data[row * width * 4..(row + 1) * width * 4]
                .as_chunks::<4>()
                .0
            {
                out.extend_from_slice(&[pixel[2], pixel[1], pixel[0], 255]);
            }
        }
        out
    }
}

fn paint(color: [u8; 3], alpha: u8) -> Paint<'static> {
    let mut paint = Paint::default();
    paint.set_color(Color::from_rgba8(color[0], color[1], color[2], alpha));
    paint.anti_alias = true;
    paint
}

fn stroke(width: f32) -> Stroke {
    Stroke {
        width,
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        ..Stroke::default()
    }
}

fn draw(pixmap: &mut Pixmap, mark: &Mark, line: f32) {
    let Some(((x0, y0), (x1, y1))) = mark.span() else {
        return;
    };
    let identity = Transform::identity();
    match mark.tool {
        Tool::Pen | Tool::Marker => {
            // A curve through the midpoints, with each point as its control:
            // smooth bends instead of the corners of a polyline.
            let mut path = PathBuilder::new();
            path.move_to(x0, y0);
            for pair in mark.points[1..].windows(2) {
                let ((ax, ay), (bx, by)) = (pair[0], pair[1]);
                path.quad_to(ax, ay, (ax + bx) / 2.0, (ay + by) / 2.0);
            }
            path.line_to(x1, y1);
            let (width, alpha) = if mark.tool == Tool::Marker {
                (line * 4.0, 110)
            } else {
                (line, 255)
            };
            if let Some(path) = path.finish() {
                pixmap.stroke_path(
                    &path,
                    &paint(mark.color, alpha),
                    &stroke(width),
                    identity,
                    None,
                );
            }
        }
        Tool::Rect => {
            let rect = Rect::from_ltrb(x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1));
            if let Some(path) = rect.map(PathBuilder::from_rect) {
                let mut corners = stroke(line);
                corners.line_cap = LineCap::Square;
                pixmap.stroke_path(&path, &paint(mark.color, 255), &corners, identity, None);
            }
        }
        Tool::Arrow => {
            let (dx, dy) = (x1 - x0, y1 - y0);
            let length = (dx * dx + dy * dy).sqrt();
            if length < 1.0 {
                return;
            }
            let (ux, uy) = (dx / length, dy / length);
            let head = (line * 4.5).min(length);
            let half = line * 2.6;
            let (bx, by) = (x1 - ux * head, y1 - uy * head);
            let mut shaft = PathBuilder::new();
            shaft.move_to(x0, y0);
            shaft.line_to(x1 - ux * head * 0.6, y1 - uy * head * 0.6);
            let color = paint(mark.color, 255);
            if let Some(path) = shaft.finish() {
                pixmap.stroke_path(&path, &color, &stroke(line), identity, None);
            }
            let mut tip = PathBuilder::new();
            tip.move_to(x1, y1);
            tip.line_to(bx - uy * half, by + ux * half);
            tip.line_to(bx + uy * half, by - ux * half);
            tip.close();
            if let Some(path) = tip.finish() {
                pixmap.fill_path(&path, &color, FillRule::Winding, identity, None);
            }
        }
        Tool::Pixelate => pixelate(pixmap, (x0, y0), (x1, y1), (line * 3.0).max(8.0) as usize),
    }
}

/// Each `block`-sized square of the area becomes its average color.
fn pixelate(pixmap: &mut Pixmap, a: (f32, f32), b: (f32, f32), block: usize) {
    let (width, height) = (pixmap.width() as usize, pixmap.height() as usize);
    let clamp = |v: f32, max: usize| (v.max(0.0) as usize).min(max);
    let (left, right) = (clamp(a.0.min(b.0), width), clamp(a.0.max(b.0), width));
    let (top, bottom) = (clamp(a.1.min(b.1), height), clamp(a.1.max(b.1), height));
    let data = pixmap.data_mut();
    for by in (top..bottom).step_by(block) {
        for bx in (left..right).step_by(block) {
            let (ex, ey) = ((bx + block).min(right), (by + block).min(bottom));
            let mut sum = [0u64; 4];
            for y in by..ey {
                for x in bx..ex {
                    let p = (y * width + x) * 4;
                    for (s, &v) in sum.iter_mut().zip(&data[p..p + 4]) {
                        *s += u64::from(v);
                    }
                }
            }
            let count = ((ex - bx) * (ey - by)).max(1) as u64;
            let average = sum.map(|s| (s / count) as u8);
            for y in by..ey {
                for x in bx..ex {
                    let p = (y * width + x) * 4;
                    data[p..p + 4].copy_from_slice(&average);
                }
            }
        }
    }
}

/// A point in a view `view_w` x `view_h` showing the picture scaled to fit
/// and centred, as a point in the picture, kept inside it.
pub fn to_picture(x: f32, y: f32, view_w: f32, view_h: f32, width: u32, height: u32) -> (f32, f32) {
    let (w, h) = (width as f32, height as f32);
    let scale = (view_w / w).min(view_h / h).max(f32::EPSILON);
    let (left, top) = ((view_w - w * scale) / 2.0, (view_h - h * scale) / 2.0);
    (
        ((x - left) / scale).clamp(0.0, w),
        ((y - top) / scale).clamp(0.0, h),
    )
}

/// "Screenshot 2026-11-11 153012.png" for a local time in Unix seconds.
pub fn file_name(local: i64) -> String {
    format!("Screenshot {}.png", stamp(local))
}

/// "2026-11-11 153012" for a local time in Unix seconds.
pub fn stamp(local: i64) -> String {
    let days = local.div_euclid(86_400);
    let secs = local.rem_euclid(86_400);
    // Days to a civil date (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}{:02}{:02}",
        secs / 3600,
        secs % 3600 / 60,
        secs % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grey(width: u32, height: u32) -> Canvas {
        Canvas::new(&vec![200u8; (width * height * 4) as usize], width, height).unwrap()
    }

    fn at(canvas: &mut Canvas, x: u32, y: u32) -> [u8; 4] {
        let p = ((y * canvas.width() + x) * 4) as usize;
        canvas.pixels()[p..p + 4].try_into().unwrap()
    }

    #[test]
    fn marks_draw_and_undo_takes_them_away() {
        let mut canvas = grey(200, 100);
        canvas.begin(Tool::Arrow, COLORS[0], 20.0, 50.0);
        canvas.extend(180.0, 50.0);
        // Shown while dragging, before it is kept.
        assert_eq!(at(&mut canvas, 60, 50), [229, 57, 53, 255]);
        canvas.end();
        assert!(canvas.can_undo());
        assert_eq!(at(&mut canvas, 60, 50), [229, 57, 53, 255]);
        assert_eq!(at(&mut canvas, 60, 10), [200, 200, 200, 255]);
        assert!(canvas.undo());
        assert_eq!(at(&mut canvas, 60, 50), [200, 200, 200, 255]);
        assert!(!canvas.undo());
    }

    #[test]
    fn strokes_bend_smoothly_instead_of_cornering() {
        let mut canvas = grey(200, 100);
        canvas.begin(Tool::Pen, COLORS[0], 20.0, 50.0);
        canvas.extend(60.0, 10.0);
        canvas.extend(100.0, 50.0);
        canvas.end();
        // A polyline would reach the corner at (60, 10); the curve passes
        // well below it and still meets both ends.
        assert_eq!(at(&mut canvas, 60, 11), [200, 200, 200, 255]);
        assert_eq!(at(&mut canvas, 55, 25), [229, 57, 53, 255]);
        assert_eq!(at(&mut canvas, 99, 49), [229, 57, 53, 255]);
    }

    #[test]
    fn a_click_without_a_drag_draws_nothing() {
        let mut canvas = grey(100, 100);
        canvas.begin(Tool::Rect, COLORS[3], 50.0, 50.0);
        canvas.end();
        canvas.begin(Tool::Pen, COLORS[3], 50.0, 50.0);
        canvas.end();
        assert!(!canvas.can_undo());
    }

    #[test]
    fn boxes_and_highlights_land_where_drawn() {
        let mut canvas = grey(200, 200);
        canvas.begin(Tool::Rect, COLORS[3], 50.0, 50.0);
        canvas.extend(150.0, 150.0);
        canvas.end();
        assert_eq!(at(&mut canvas, 100, 50), [30, 136, 229, 255]);
        assert_eq!(at(&mut canvas, 100, 100), [200, 200, 200, 255]);
        canvas.begin(Tool::Marker, COLORS[1], 10.0, 180.0);
        canvas.extend(190.0, 180.0);
        canvas.end();
        let lit = at(&mut canvas, 100, 180);
        assert!(lit[2] < 200 && lit[0] > 200, "{lit:?}");
    }

    #[test]
    fn pixelate_turns_squares_into_one_colour() {
        let (width, height) = (64u32, 64u32);
        let rgba: Vec<u8> = (0..width * height)
            .flat_map(|i| [(i % 251) as u8, 0, 0, 255])
            .collect();
        let mut canvas = Canvas::new(&rgba, width, height).unwrap();
        canvas.begin(Tool::Pixelate, COLORS[0], 0.0, 0.0);
        canvas.extend(32.0, 32.0);
        canvas.end();
        assert_eq!(at(&mut canvas, 0, 0), at(&mut canvas, 7, 7));
        assert_ne!(at(&mut canvas, 40, 40), at(&mut canvas, 41, 40));
    }

    #[test]
    fn view_points_map_into_the_picture() {
        // A 400x200 picture in an 800x800 view: scale 2, centred vertically.
        assert_eq!(
            to_picture(400.0, 400.0, 800.0, 800.0, 400, 200),
            (200.0, 100.0)
        );
        assert_eq!(to_picture(0.0, 200.0, 800.0, 800.0, 400, 200), (0.0, 0.0));
        assert_eq!(
            to_picture(900.0, 900.0, 800.0, 800.0, 400, 200),
            (400.0, 200.0)
        );
    }

    #[test]
    fn dib_and_png_hold_the_picture() {
        let mut rgba = vec![0u8; 2 * 2 * 4];
        rgba[..4].copy_from_slice(&[10, 20, 30, 255]);
        let canvas = Canvas::new(&rgba, 2, 2).unwrap();
        let dib = canvas.dib();
        assert_eq!(dib.len(), 40 + 16);
        assert_eq!(&dib[4..8], &2u32.to_le_bytes());
        // Bottom-up: the top-left pixel is in the last row.
        assert_eq!(&dib[40 + 8..40 + 12], &[30, 20, 10, 255]);
        let png = canvas.png().unwrap();
        let back = image::load_from_memory(&png).unwrap().to_rgba8();
        assert_eq!((back.width(), back.height()), (2, 2));
        assert_eq!(back.get_pixel(0, 0).0, [10, 20, 30, 255]);
    }

    #[test]
    fn file_names_carry_the_local_time() {
        // 2026-11-11 15:30:12 as Unix seconds.
        assert_eq!(file_name(1_794_411_012), "Screenshot 2026-11-11 153012.png");
        assert_eq!(file_name(0), "Screenshot 1970-01-01 000000.png");
    }
}
