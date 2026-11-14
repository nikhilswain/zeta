// SPDX-License-Identifier: GPL-3.0-or-later
//! The island's liquid shape: a pill and a drop, joined by a smooth minimum
//! of their distance fields, sized by springs. Units are logical pixels in
//! the island window.

use slint::{Rgba8Pixel, SharedPixelBuffer};

pub const WIDTH: f32 = 780.0;
pub const HEIGHT: f32 = 380.0;
/// The open panel's usual width.
pub const OPEN_WIDTH: f32 = 520.0;
pub const TOP: f32 = 6.0;

/// Where on the monitor the island sits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Anchor {
    #[default]
    Top,
    TopLeft,
    TopRight,
    Left,
    Right,
    Bottom,
    BottomLeft,
    BottomRight,
}

impl Anchor {
    pub const ALL: [Anchor; 8] = [
        Anchor::Top,
        Anchor::TopLeft,
        Anchor::TopRight,
        Anchor::Left,
        Anchor::Right,
        Anchor::Bottom,
        Anchor::BottomLeft,
        Anchor::BottomRight,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Anchor::Top => "top",
            Anchor::TopLeft => "top-left",
            Anchor::TopRight => "top-right",
            Anchor::Left => "left",
            Anchor::Right => "right",
            Anchor::Bottom => "bottom",
            Anchor::BottomLeft => "bottom-left",
            Anchor::BottomRight => "bottom-right",
        }
    }

    pub fn from_key(key: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|a| a.key() == key)
            .unwrap_or_default()
    }

    /// Gap between the shape and the screen edges it sits against.
    pub fn edge(self) -> f32 {
        if self == Anchor::Top { TOP } else { 12.0 }
    }

    /// (horizontal, vertical): -1 start, 0 centre, 1 end.
    pub fn align(self) -> (i8, i8) {
        match self {
            Anchor::Top => (0, -1),
            Anchor::TopLeft => (-1, -1),
            Anchor::TopRight => (1, -1),
            Anchor::Left => (-1, 0),
            Anchor::Right => (1, 0),
            Anchor::Bottom => (0, 1),
            Anchor::BottomLeft => (-1, 1),
            Anchor::BottomRight => (1, 1),
        }
    }

    /// Which way the drop hangs: into the screen.
    fn inward(self) -> (f32, f32) {
        match self {
            Anchor::Left => (1.0, 0.0),
            Anchor::Right => (-1.0, 0.0),
            Anchor::Bottom | Anchor::BottomLeft | Anchor::BottomRight => (0.0, -1.0),
            _ => (0.0, 1.0),
        }
    }

    pub fn corner(self) -> bool {
        let (ax, ay) = self.align();
        ax != 0 && ay != 0
    }

    /// On the left or right edge: the pill stands upright there.
    pub fn sideways(self) -> bool {
        self.inward().0 != 0.0
    }
}

/// The island's closed look.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Look {
    #[default]
    Pill,
    /// A small round drop.
    Drop,
}

impl Look {
    /// `setting` is "pill", "drop" or "auto": the pill on an edge, the
    /// drop in a corner.
    pub fn for_setting(setting: &str, anchor: Anchor) -> Self {
        match setting {
            "pill" => Look::Pill,
            "drop" => Look::Drop,
            _ if anchor.corner() => Look::Drop,
            _ => Look::Pill,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Pose {
    /// Wider when it shows a count.
    Rest {
        wide: bool,
    },
    Hover,
    /// Something is being dragged over it: a drop hangs below the pill.
    Drop,
    Open {
        width: f32,
        height: f32,
    },
}

impl Pose {
    /// Open at the usual width.
    pub fn open(height: f32) -> Self {
        Pose::Open {
            width: OPEN_WIDTH,
            height,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shape {
    pub w: f32,
    pub h: f32,
    pub r: f32,
    pub drop_r: f32,
    /// The drop's centre, measured from the screen edge it hangs from.
    pub drop_y: f32,
    pub content: f32,
}

pub fn shape_for(pose: Pose, look: Look, anchor: Anchor) -> Shape {
    let edge = anchor.edge();
    let across = |w: f32, h: f32| if anchor.sideways() { w } else { h };
    let pill = |w: f32, h: f32| Shape {
        w,
        h,
        r: w.min(h) / 2.0,
        drop_r: 0.0,
        drop_y: edge + across(w, h) / 2.0,
        content: 0.0,
    };
    let round = look == Look::Drop;
    // On a side edge the pill stands upright.
    let turned = |long: f32, thick: f32| {
        if anchor.sideways() {
            pill(thick, long)
        } else {
            pill(long, thick)
        }
    };
    match pose {
        Pose::Rest { .. } if round => pill(28.0, 28.0),
        Pose::Rest { wide: false } => turned(150.0, 30.0),
        Pose::Rest { wide: true } => turned(180.0, 30.0),
        Pose::Hover if round => pill(40.0, 40.0),
        Pose::Hover => turned(200.0, 36.0),
        Pose::Drop => {
            let (w, h) = match (round, anchor.sideways()) {
                (true, _) => (48.0, 48.0),
                (false, true) => (40.0, 240.0),
                (false, false) => (240.0, 40.0),
            };
            Shape {
                drop_r: DROP_R,
                drop_y: edge + across(w, h) + DROP_GAP + DROP_R,
                ..pill(w, h)
            }
        }
        Pose::Open { width, height } => Shape {
            r: 28.0,
            content: 1.0,
            ..pill(
                width.clamp(200.0, WIDTH - 2.0 * (MELT + 2.0)),
                // An upright pill opens into a panel at least as tall as
                // itself, so the pointer that opened it is still inside.
                height
                    .max(if anchor.sideways() && !round {
                        204.0
                    } else {
                        0.0
                    })
                    .clamp(60.0, HEIGHT - edge - 4.0),
            )
        },
    }
}

const DROP_R: f32 = 26.0;
const DROP_GAP: f32 = 8.0;
/// How far the goo reaches between shapes.
const MELT: f32 = 26.0;

#[derive(Debug, Clone, Copy)]
struct Spring {
    x: f32,
    v: f32,
    k: f32,
    d: f32,
}

impl Spring {
    fn new(x: f32, k: f32, d: f32) -> Self {
        Spring { x, v: 0.0, k, d }
    }
    fn step(&mut self, target: f32, dt: f32) {
        let a = -self.k * (self.x - target) - self.d * self.v;
        self.v += a * dt;
        self.x += self.v * dt;
    }
    fn settled(&self, target: f32) -> bool {
        (self.x - target).abs() < 0.05 && self.v.abs() < 0.05
    }
    fn snap(&mut self, target: f32) {
        self.x = target;
        self.v = 0.0;
    }
}

/// Picked up and carried: a drop of water. A few balls of liquid chase the
/// pointer one behind the other and melt into one body, so it stretches
/// into a teardrop when pulled and gathers back into a round drop at rest.
/// Positions are in the window.
#[derive(Debug, Clone, Copy)]
struct Carry {
    target: (f32, f32),
    pts: [(f32, f32); BALLS],
    vel: [(f32, f32); BALLS],
}

const BALLS: usize = 4;
/// The round drop the balls make when they sit together.
const CARRY_R: f32 = 20.0;
/// Each ball's size alone; their squares add up to `CARRY_R` squared.
const BALL_R: [f32; BALLS] = [14.0, 11.0, 8.0, 4.4];
/// How far each ball may fall behind the one ahead (the first: the pointer).
const LEASH: [f32; BALLS] = [22.0, 17.0, 15.0, 13.0];
const BALL_K: [f32; BALLS] = [900.0, 520.0, 380.0, 280.0];
const BALL_D: [f32; BALLS] = [44.0, 31.0, 25.0, 20.0];

impl Carry {
    fn leash(&mut self) {
        let mut ahead = self.target;
        for (p, max) in self.pts.iter_mut().zip(LEASH) {
            let (x, y) = (p.0 - ahead.0, p.1 - ahead.1);
            let len = (x * x + y * y).sqrt();
            if len > max {
                *p = (ahead.0 + x * max / len, ahead.1 + y * max / len);
            }
            ahead = *p;
        }
    }

    fn calm(&self) -> bool {
        let tip = self.pts[BALLS - 1];
        let apart = (tip.0 - self.target.0).abs() + (tip.1 - self.target.1).abs();
        let speed: f32 = self.vel.iter().map(|v| v.0.abs() + v.1.abs()).sum();
        apart < 0.4 && speed < 3.0
    }

    /// Distance to the liquid's surface, about right near it: the balls'
    /// pulls add up, and the surface is where the sum reaches one.
    fn field(&self, x: f32, y: f32) -> f32 {
        let (mut f, mut gx, mut gy) = (0.0f32, 0.0f32, 0.0f32);
        for (p, r) in self.pts.iter().zip(BALL_R) {
            let (dx, dy) = (x - p.0, y - p.1);
            let d2 = dx * dx + dy * dy + 0.05;
            let pull = r * r / d2;
            f += pull;
            gx -= 2.0 * pull * dx / d2;
            gy -= 2.0 * pull * dy / d2;
        }
        // 1/sqrt(sum) grows evenly with distance (for one ball it is d/r),
        // so dividing by its slope gives pixels, deep inside too.
        let g = 1.0 / f.sqrt();
        let slope = (0.5 * g * g * g * (gx * gx + gy * gy).sqrt()).max(1e-3);
        ((g - 1.0) / slope).clamp(-60.0, 60.0)
    }
}

/// A line around the island so it shows on dark backgrounds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Border {
    pub rgb: [u8; 3],
    /// Colours sweep around the shape instead of `rgb`.
    pub gradient: bool,
    /// 0..1: how far round the sweep has turned.
    pub phase: f32,
}

const SWEEP: [[f32; 3]; 4] = [
    [90.0, 200.0, 250.0],
    [175.0, 82.0, 222.0],
    [255.0, 45.0, 85.0],
    [255.0, 159.0, 10.0],
];

impl Border {
    fn width(&self) -> f32 {
        if self.gradient { 2.0 } else { 1.5 }
    }

    /// The colour at an angle (in turns) round the shape.
    fn at(&self, turn: f32) -> [f32; 3] {
        if !self.gradient {
            // A plain line is toned down so it does not glare.
            return self.rgb.map(|c| f32::from(c) * 0.62);
        }
        let u = (turn + self.phase).rem_euclid(1.0) * SWEEP.len() as f32;
        let (i, t) = (u as usize % SWEEP.len(), u.fract());
        let (a, b) = (SWEEP[i], SWEEP[(i + 1) % SWEEP.len()]);
        [0, 1, 2].map(|c| a[c] + (b[c] - a[c]) * t)
    }
}

pub struct Goo {
    pose: Pose,
    anchor: Anchor,
    look: Look,
    carry: Option<Carry>,
    border: Option<Border>,
    /// The last pose change made it bigger.
    growing: bool,
    // w, h, r, drop_r, drop_y, content
    springs: [Spring; 6],
}

impl Goo {
    pub fn new(pose: Pose) -> Self {
        let t = shape_for(pose, Look::Pill, Anchor::Top);
        Goo {
            pose,
            anchor: Anchor::Top,
            look: Look::Pill,
            carry: None,
            border: None,
            growing: false,
            springs: [
                Spring::new(t.w, 380.0, 25.0),
                Spring::new(t.h, 360.0, 24.0),
                Spring::new(t.r, 360.0, 27.0),
                // The drop is slower, so the goo stretches before it snaps.
                Spring::new(t.drop_r, 240.0, 18.0),
                Spring::new(t.drop_y, 240.0, 18.0),
                Spring::new(t.content, 420.0, 40.0),
            ],
        }
    }

    pub fn pose(&self) -> Pose {
        self.pose
    }

    pub fn anchor(&self) -> Anchor {
        self.anchor
    }

    pub fn look(&self) -> Look {
        self.look
    }

    /// Move it or change its look; jumps there with no animation.
    pub fn set_place(&mut self, anchor: Anchor, look: Look) {
        if (anchor, look) != (self.anchor, self.look) {
            self.anchor = anchor;
            self.look = look;
            self.snap();
        }
    }

    /// Pick it up: it becomes a blob at the window's centre.
    pub fn carry_start(&mut self) {
        let at = (WIDTH / 2.0, HEIGHT / 2.0);
        self.carry = Some(Carry {
            target: at,
            pts: [at; BALLS],
            vel: [(0.0, 0.0); BALLS],
        });
    }

    pub fn carried(&self) -> bool {
        self.carry.is_some()
    }

    /// Carried and gathered back into a still, round drop.
    pub fn calm(&self) -> bool {
        self.carry.is_none_or(|c| c.calm())
    }

    /// The pointer is at (`x`, `y`) in the window, and the window itself
    /// moved by `shift` since the last call: the water stays where it was
    /// on screen, up to its leash.
    pub fn carry_to(&mut self, x: f32, y: f32, shift: (f32, f32)) {
        if let Some(c) = self.carry.as_mut() {
            c.target = (x, y);
            for p in &mut c.pts {
                *p = (p.0 - shift.0, p.1 - shift.1);
            }
            c.leash();
        }
    }

    /// Returns true when the border changed and the shape needs redrawing.
    pub fn set_border(&mut self, border: Option<Border>) -> bool {
        let changed = self.border != border;
        self.border = border;
        changed
    }

    /// Put it down at `anchor`: the blob melts into the resting shape there.
    pub fn land(&mut self, anchor: Anchor, look: Look) {
        self.carry = None;
        self.anchor = anchor;
        self.look = look;
        self.snap();
        self.springs[0].snap(CARRY_R * 2.0);
        self.springs[1].snap(CARRY_R * 2.0);
        self.springs[2].snap(CARRY_R);
    }

    pub fn set_pose(&mut self, pose: Pose) {
        let t = shape_for(pose, self.look, self.anchor);
        self.growing = t.w * t.h > self.springs[0].x * self.springs[1].x;
        self.pose = pose;
    }

    fn targets(&self) -> [f32; 6] {
        let t = shape_for(self.pose, self.look, self.anchor);
        // Content fades in only once the panel is mostly open.
        let content = if t.content > 0.0 && self.springs[0].x > t.w * 0.8 {
            t.content
        } else {
            0.0
        };
        [t.w, t.h, t.r, t.drop_r, t.drop_y, content]
    }

    /// Advance by `dt` seconds; true while anything still moves.
    pub fn step(&mut self, dt: f32) -> bool {
        const SUBSTEPS: usize = 4;
        let h = dt.min(0.05) / SUBSTEPS as f32;
        for _ in 0..SUBSTEPS {
            let targets = self.targets();
            // Opening springs out like a droplet; closing is quick and firm.
            let grows = self.growing;
            let tune = if grows {
                [(560.0, 28.0), (440.0, 25.0), (480.0, 30.0)]
            } else {
                [(760.0, 46.0), (760.0, 46.0), (760.0, 48.0)]
            };
            for (spring, (k, d)) in self.springs.iter_mut().zip(tune) {
                spring.k = k;
                spring.d = d;
            }
            for (spring, target) in self.springs.iter_mut().zip(targets) {
                spring.step(target, h);
            }
            // No drop showing: its place just follows the pill.
            if targets[3] == 0.0 && self.springs[3].x.abs() < 0.5 {
                self.springs[4].snap(targets[4]);
            }
            if let Some(c) = self.carry.as_mut() {
                // Each ball chases the one ahead, looser further back.
                let mut ahead = c.target;
                for (i, (p, v)) in c.pts.iter_mut().zip(c.vel.iter_mut()).enumerate() {
                    v.0 += (-BALL_K[i] * (p.0 - ahead.0) - BALL_D[i] * v.0) * h;
                    v.1 += (-BALL_K[i] * (p.1 - ahead.1) - BALL_D[i] * v.1) * h;
                    p.0 += v.0 * h;
                    p.1 += v.1 * h;
                    ahead = *p;
                }
                c.leash();
            }
        }
        if let Some(c) = self.carry {
            return !c.calm();
        }
        let targets = self.targets();
        !self
            .springs
            .iter()
            .zip(targets)
            .all(|(spring, target)| spring.settled(target))
    }

    /// Jump to the pose with no animation.
    pub fn snap(&mut self) {
        let t = shape_for(self.pose, self.look, self.anchor);
        let targets = [t.w, t.h, t.r, t.drop_r, t.drop_y, t.content];
        for (spring, target) in self.springs.iter_mut().zip(targets) {
            spring.snap(target);
        }
    }

    pub fn shape(&self) -> Shape {
        let [w, h, r, drop_r, drop_y, content] = self.springs.map(|s| s.x);
        Shape {
            w,
            h,
            r,
            drop_r,
            drop_y,
            content,
        }
    }

    /// Signed distance to the outline; negative inside.
    pub fn field(&self, x: f32, y: f32) -> f32 {
        if let Some(c) = self.carry {
            return c.field(x, y);
        }
        let s = self.shape();
        let (px, py, w, h) = self.pill();
        let pill = round_box(
            x - (px + w / 2.0),
            y - (py + h / 2.0),
            w / 2.0,
            h / 2.0,
            s.r,
        );
        let drop_r = s.drop_r.max(0.0);
        if drop_r < 0.5 {
            return pill;
        }
        let (dx, dy) = self.drop_center();
        let drop = ((x - dx).powi(2) + (y - dy).powi(2)).sqrt() - drop_r;
        let k = MELT * (drop_r / 12.0).clamp(0.0, 1.0);
        smooth_min(pill, drop, k)
    }

    /// Is the pointer over the island: inside the shape (with a little slack),
    /// or in the strip between it and the screen edges it sits against.
    pub fn hit(&self, x: f32, y: f32) -> bool {
        if self.carried() {
            return self.field(x, y) < 2.0;
        }
        let (px, py, w, h) = self.pill();
        let (ax, ay) = self.anchor.align();
        let left = if ax < 0 { 0.0 } else { px };
        let right = if ax > 0 { WIDTH } else { px + w };
        let top = if ay < 0 { 0.0 } else { py };
        let bottom = if ay > 0 { HEIGHT } else { py + h };
        let strip = (left..=right).contains(&x) && (top..=bottom).contains(&y);
        strip || self.field(x, y) < 2.0
    }

    pub fn contains(&self, x: f32, y: f32) -> bool {
        self.field(x, y) < 0.0
    }

    /// The pill's rectangle (x, y, w, h), where content is laid out.
    pub fn pill(&self) -> (f32, f32, f32, f32) {
        if let Some(c) = self.carry {
            let d = CARRY_R * 2.0;
            return (c.pts[0].0 - CARRY_R, c.pts[0].1 - CARRY_R, d, d);
        }
        let s = self.shape();
        let edge = self.anchor.edge();
        let (ax, ay) = self.anchor.align();
        let place = |a: i8, size: f32, span: f32| match a {
            -1 => edge,
            0 => (span - size) / 2.0,
            _ => span - edge - size,
        };
        (place(ax, s.w, WIDTH), place(ay, s.h, HEIGHT), s.w, s.h)
    }

    /// Where the drop's centre is in the window.
    pub fn drop_center(&self) -> (f32, f32) {
        if let Some(c) = self.carry {
            return c.pts[0];
        }
        let s = self.shape();
        let (px, py, w, h) = self.pill();
        match self.anchor.inward() {
            (ix, _) if ix > 0.0 => (s.drop_y, py + h / 2.0),
            (ix, _) if ix < 0.0 => (WIDTH - s.drop_y, py + h / 2.0),
            (_, iy) if iy > 0.0 => (px + w / 2.0, s.drop_y),
            _ => (px + w / 2.0, HEIGHT - s.drop_y),
        }
    }

    /// Black, antialiased, premultiplied; only the shape's bounds are touched.
    pub fn render(&self, scale: f32, width: u32, height: u32) -> SharedPixelBuffer<Rgba8Pixel> {
        let mut buf = SharedPixelBuffer::<Rgba8Pixel>::new(width, height);
        let s = self.shape();
        let reach = MELT + 2.0;
        let (px, py, w, h) = self.pill();
        let (dx, dy) = self.drop_center();
        let dr = s.drop_r.max(0.0);
        let (mut left, mut right) = (px.min(dx - dr), (px + w).max(dx + dr));
        let (mut top, mut bottom) = (py.min(dy - dr), (py + h).max(dy + dr));
        if let Some(c) = self.carry {
            for p in c.pts {
                (left, right) = (left.min(p.0 - CARRY_R), right.max(p.0 + CARRY_R));
                (top, bottom) = (top.min(p.1 - CARRY_R), bottom.max(p.1 + CARRY_R));
            }
        }
        let x0 = ((left - reach) * scale).floor().max(0.0) as u32;
        let x1 = (((right + reach) * scale).ceil().max(0.0) as u32).min(width);
        let y0 = ((top - reach) * scale).floor().max(0.0) as u32;
        let y1 = (((bottom + reach) * scale).ceil().max(0.0) as u32).min(height);
        // A drop beside the pill can leave a gap in a row: draw every pixel.
        let one_span = !self.carried() && (!self.anchor.sideways() || dr < 0.5);
        let pixels = buf.make_mut_slice();
        let black = Rgba8Pixel {
            r: 0,
            g: 0,
            b: 0,
            a: 255,
        };
        let border = self.border;
        let rim = border.map_or(0.0, |b| b.width());
        let (mid_x, mid_y) = ((left + right) / 2.0, (top + bottom) / 2.0);
        // With the drop above or below the pill each row's ink is one span
        // that only changes near its two ends: work those out, fill the
        // middle. "Deep" is solid black, past any border.
        for row_y in y0..y1 {
            let y = (row_y as f32 + 0.5) / scale;
            let row = &mut pixels[(row_y * width) as usize..][..width as usize];
            let mut paint = |px: u32| {
                let x = (px as f32 + 0.5) / scale;
                let sd = self.field(x, y);
                let cover = (0.5 - sd * scale).clamp(0.0, 1.0);
                let edge = if rim > 0.0 {
                    (0.5 + (sd + rim) * scale).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let mut rgb = [0.0f32; 3];
                if let Some(b) = border
                    && edge > 0.0
                    && cover > 0.0
                {
                    let turn = (y - mid_y).atan2(x - mid_x) / std::f32::consts::TAU;
                    rgb = b.at(turn).map(|c| c * edge * cover);
                }
                row[px as usize] = Rgba8Pixel {
                    r: rgb[0].round() as u8,
                    g: rgb[1].round() as u8,
                    b: rgb[2].round() as u8,
                    a: (cover * 255.0).round() as u8,
                };
                cover >= 1.0 && edge <= 0.0
            };
            if !one_span {
                (x0..x1).for_each(|px| {
                    paint(px);
                });
                continue;
            }
            let Some(first) = (x0..x1).find(|&px| paint(px)) else {
                continue;
            };
            let last = (first + 1..x1).rev().find(|&px| paint(px)).unwrap_or(first);
            for px in first + 1..last {
                row[px as usize] = black;
            }
        }
        buf
    }
}

/// Distance from (px, py) to a box of half-size (hw, hh) and corner radius r,
/// centred on the origin.
fn round_box(px: f32, py: f32, hw: f32, hh: f32, r: f32) -> f32 {
    let r = r.min(hw).min(hh).max(0.0);
    let qx = px.abs() - (hw - r);
    let qy = py.abs() - (hh - r);
    let (ox, oy) = (qx.max(0.0), qy.max(0.0));
    (ox * ox + oy * oy).sqrt() + qx.max(qy).min(0.0) - r
}

fn smooth_min(a: f32, b: f32, k: f32) -> f32 {
    if k <= 0.0 {
        return a.min(b);
    }
    let h = (k - (a - b).abs()).max(0.0) / k;
    a.min(b) - h * h * k * 0.25
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settle(goo: &mut Goo) -> usize {
        let mut frames = 0;
        while goo.step(1.0 / 120.0) {
            frames += 1;
            assert!(frames < 600, "springs never settled");
        }
        frames
    }

    #[test]
    fn springs_settle_on_the_new_pose() {
        let mut goo = Goo::new(Pose::Rest { wide: false });
        goo.set_pose(Pose::open(150.0));
        assert!(settle(&mut goo) > 10, "it should animate, not jump");
        let want = shape_for(Pose::open(150.0), Look::Pill, Anchor::Top);
        let got = goo.shape();
        assert!((got.w - want.w).abs() < 0.5 && (got.h - 150.0).abs() < 0.5);
        assert!((got.content - 1.0).abs() < 0.05);
    }

    #[test]
    fn snap_jumps_without_motion() {
        let mut goo = Goo::new(Pose::Rest { wide: false });
        goo.set_pose(Pose::Hover);
        goo.snap();
        assert!(!goo.step(1.0 / 120.0));
        assert_eq!(goo.shape(), shape_for(Pose::Hover, Look::Pill, Anchor::Top));
    }

    /// Every pixel on its own: what `render` must match.
    fn reference(goo: &Goo, scale: f32, width: u32, height: u32) -> Vec<u8> {
        let mut out = vec![0u8; (width * height) as usize];
        for py in 0..height {
            for px in 0..width {
                let x = (px as f32 + 0.5) / scale;
                let y = (py as f32 + 0.5) / scale;
                let coverage = (0.5 - goo.field(x, y) * scale).clamp(0.0, 1.0);
                out[(py * width + px) as usize] = (coverage * 255.0).round() as u8;
            }
        }
        out
    }

    #[test]
    fn render_matches_the_field_in_every_pose_and_mid_flight() {
        let poses = [
            Pose::Rest { wide: false },
            Pose::Rest { wide: true },
            Pose::Hover,
            Pose::Drop,
            Pose::open(152.0),
        ];
        for scale in [1.0f32, 1.25, 1.5, 2.0] {
            let (w, h) = (
                (WIDTH * scale).round() as u32,
                (HEIGHT * scale).round() as u32,
            );
            for from in poses {
                for to in poses {
                    let mut goo = Goo::new(from);
                    goo.snap();
                    goo.set_pose(to);
                    for frames in [0, 3, 12] {
                        for _ in 0..frames {
                            goo.step(1.0 / 60.0);
                        }
                        let got: Vec<u8> = goo
                            .render(scale, w, h)
                            .as_slice()
                            .iter()
                            .map(|p| p.a)
                            .collect();
                        assert!(
                            got == reference(&goo, scale, w, h),
                            "{from:?} -> {to:?} at {scale} after {frames}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn the_screen_edge_above_the_pill_counts_as_over_it() {
        let goo = Goo::new(Pose::Rest { wide: false });
        assert!(
            goo.hit(WIDTH / 2.0, 0.0),
            "pointer pushed against the top edge"
        );
        assert!(goo.hit(WIDTH / 2.0 + 70.0, 1.0));
        assert!(!goo.hit(WIDTH / 2.0 + 120.0, 0.0), "beside the pill");
        assert!(!goo.hit(WIDTH / 2.0, 60.0));
    }

    #[test]
    fn the_resting_pill_is_small_and_centred() {
        let goo = Goo::new(Pose::Rest { wide: false });
        assert!(goo.contains(WIDTH / 2.0, TOP + 10.0));
        assert!(!goo.contains(5.0, 5.0));
        assert!(!goo.contains(WIDTH / 2.0, 80.0));
        let wide = Goo::new(Pose::Rest { wide: true });
        assert!(wide.shape().w > goo.shape().w);
    }

    #[test]
    fn the_drop_hangs_below_the_pill_joined_by_goo() {
        let mut goo = Goo::new(Pose::Drop);
        goo.snap();
        let s = goo.shape();
        let pill_bottom = TOP + s.h;
        assert!(
            s.drop_y - s.drop_r > pill_bottom,
            "the drop is its own blob"
        );
        assert!(goo.contains(WIDTH / 2.0, s.drop_y));
        let neck = (pill_bottom + s.drop_y - s.drop_r) / 2.0;
        assert!(goo.contains(WIDTH / 2.0, neck), "goo joins them");
        let rest = shape_for(Pose::Rest { wide: false }, Look::Pill, Anchor::Top);
        assert_eq!(rest.drop_r, 0.0);
    }

    #[test]
    fn render_fills_the_shape_and_nothing_else() {
        let goo = Goo::new(Pose::Rest { wide: false });
        let (w, h) = (WIDTH as u32 * 3 / 2, HEIGHT as u32 * 3 / 2);
        let buf = goo.render(1.5, w, h);
        let at =
            |x: f32, y: f32| buf.as_slice()[(y * 1.5) as usize * w as usize + (x * 1.5) as usize];
        assert_eq!(at(WIDTH / 2.0, TOP + 10.0).a, 255);
        assert_eq!(at(10.0, 10.0).a, 0);
        assert_eq!(at(WIDTH / 2.0, 120.0).a, 0);
    }

    #[test]
    fn each_spot_hugs_its_edges_and_the_drop_hangs_inward() {
        for anchor in Anchor::ALL {
            let mut goo = Goo::new(Pose::Drop);
            goo.set_place(anchor, Look::Drop);
            let (x, y, w, h) = goo.pill();
            let e = anchor.edge();
            let (ax, ay) = anchor.align();
            assert!(
                x >= 0.0 && y >= 0.0 && x + w <= WIDTH && y + h <= HEIGHT,
                "{anchor:?}"
            );
            match ax {
                -1 => assert_eq!(x, e),
                1 => assert_eq!(x + w, WIDTH - e),
                _ => assert_eq!(x + w / 2.0, WIDTH / 2.0),
            }
            match ay {
                -1 => assert_eq!(y, e),
                1 => assert_eq!(y + h, HEIGHT - e),
                _ => assert_eq!(y + h / 2.0, HEIGHT / 2.0),
            }
            let (dx, dy) = goo.drop_center();
            assert!(goo.contains(dx, dy), "{anchor:?} drop is part of the shape");
            assert!(goo.hit(x + w / 2.0, y + h / 2.0));
        }
    }

    #[test]
    fn the_drop_look_rests_round_and_opens_wide() {
        let s = shape_for(Pose::Rest { wide: true }, Look::Drop, Anchor::BottomRight);
        assert_eq!((s.w, s.h, s.r), (28.0, 28.0, 14.0));
        let open = shape_for(Pose::open(200.0), Look::Drop, Anchor::BottomRight);
        assert_eq!((open.w, open.h), (OPEN_WIDTH, 200.0));
        assert_eq!(Look::for_setting("auto", Anchor::Top), Look::Pill);
        assert_eq!(Look::for_setting("auto", Anchor::Left), Look::Pill);
        assert_eq!(Look::for_setting("auto", Anchor::Bottom), Look::Pill);
        assert_eq!(Look::for_setting("auto", Anchor::TopRight), Look::Drop);
        assert_eq!(Look::for_setting("drop", Anchor::Top), Look::Drop);
        assert_eq!(Anchor::from_key("bottom-left"), Anchor::BottomLeft);
        assert_eq!(Anchor::from_key("nonsense"), Anchor::Top);
    }

    #[test]
    fn a_side_drop_draws_its_gap() {
        let mut goo = Goo::new(Pose::Drop);
        goo.set_place(Anchor::Left, Look::Pill);
        let (x, y, w, h) = goo.pill();
        let buf = goo.render(1.0, WIDTH as u32, HEIGHT as u32);
        let at = |px: f32, py: f32| buf.as_slice()[py as usize * WIDTH as usize + px as usize].a;
        let (dx, _) = goo.drop_center();
        assert_eq!(at(x + w / 2.0, y + h / 2.0), 255);
        assert_eq!(at(dx, y + h / 2.0), 255);
        // Snapped, the drop sits apart from the pill above the melt line.
        assert_eq!(at(x + w / 2.0, y - 20.0), 0);
    }

    #[test]
    fn side_pills_stand_upright_and_open_inward() {
        let rest = shape_for(Pose::Rest { wide: false }, Look::Pill, Anchor::Left);
        assert_eq!((rest.w, rest.h), (30.0, 150.0));
        let mut goo = Goo::new(Pose::open(200.0));
        goo.set_place(Anchor::Right, Look::Pill);
        let (x, _, w, _) = goo.pill();
        assert_eq!(x + w, WIDTH - Anchor::Right.edge());
        assert_eq!(w, OPEN_WIDTH);
    }

    #[test]
    fn carried_water_stretches_when_pulled_and_gathers_when_still() {
        let mut goo = Goo::new(Pose::Rest { wide: false });
        goo.carry_start();
        let (cx, cy) = (WIDTH / 2.0, HEIGHT / 2.0);
        // At rest: one round drop.
        assert!(goo.calm());
        assert!(goo.contains(cx + CARRY_R - 2.0, cy) && !goo.contains(cx + CARRY_R + 2.0, cy));
        assert!(goo.contains(cx, cy - CARRY_R + 2.0) && !goo.contains(cx, cy + CARRY_R + 2.0));
        // Pulled right: it reaches the pointer's side and trails behind,
        // thinner than the round drop, and never further than its leash.
        goo.carry_to(cx + 300.0, cy, (0.0, 0.0));
        assert!(!goo.calm());
        let leash: f32 = LEASH.iter().sum();
        assert!(goo.contains(cx + 300.0 - LEASH[0], cy));
        assert!(goo.contains(cx + 300.0 - leash + 2.0, cy));
        assert!(!goo.contains(cx + 300.0 - leash - CARRY_R, cy));
        assert!(
            !goo.contains(cx + 300.0 - LEASH[0], cy + CARRY_R - 3.0),
            "stretched thin"
        );
        // The window moving under a still pointer leaves the water behind.
        goo.carry_to(cx, cy, (0.0, 0.0));
        while goo.step(1.0 / 60.0) {}
        goo.carry_to(cx, cy, (0.0, 40.0));
        assert!(goo.contains(cx, cy - 30.0) && !goo.contains(cx, cy + 30.0));
        let mut steps = 0;
        while goo.step(1.0 / 60.0) {
            steps += 1;
            assert!(steps < 600, "the water never settles");
        }
        assert!(goo.calm() && !goo.contains(cx, cy - 30.0));
        let buf = goo.render(1.0, WIDTH as u32, HEIGHT as u32);
        assert_eq!(
            buf.as_slice()[cy as usize * WIDTH as usize + cx as usize].a,
            255
        );
        goo.land(Anchor::BottomRight, Look::Drop);
        assert!(!goo.carried());
        assert_eq!(goo.shape().w, CARRY_R * 2.0);
        while goo.step(1.0 / 60.0) {}
        assert_eq!(goo.shape().w.round(), 28.0);
    }

    #[test]
    fn closing_is_quicker_than_opening() {
        let frames = |from: Pose, to: Pose| {
            let mut goo = Goo::new(from);
            goo.set_pose(to);
            let mut n = 0;
            while goo.step(1.0 / 60.0) {
                n += 1;
            }
            n
        };
        let rest = Pose::Rest { wide: false };
        let (open, close) = (
            frames(rest, Pose::open(200.0)),
            frames(Pose::open(200.0), rest),
        );
        assert!(close < open, "close {close} open {open}");
        assert!(close <= 36, "closing took {close} frames");
    }

    #[test]
    fn a_border_colours_the_rim_and_leaves_the_middle_black() {
        let mut goo = Goo::new(Pose::open(200.0));
        assert!(goo.set_border(Some(Border {
            rgb: [255, 255, 255],
            gradient: false,
            phase: 0.0,
        })));
        let buf = goo.render(1.0, WIDTH as u32, HEIGHT as u32);
        let at = |x: f32, y: f32| buf.as_slice()[y as usize * WIDTH as usize + x as usize];
        let (px, py, w, h) = goo.pill();
        let rim = at(px + w / 2.0, py + 0.5);
        assert!(rim.a == 255 && rim.r > 100, "{rim:?}");
        let rim = at(px + 0.5, py + h / 2.0);
        assert!(rim.a == 255 && rim.r > 100, "{rim:?}");
        let middle = at(px + w / 2.0, py + h / 2.0);
        assert_eq!((middle.r, middle.a), (0, 255));
        assert_eq!(at(px + w / 2.0, py + 6.0).r, 0);
        assert_eq!(at(px - 8.0, py + h / 2.0).a, 0);
        // A sweep has different colours on opposite sides.
        goo.set_border(Some(Border {
            rgb: [0, 0, 0],
            gradient: true,
            phase: 0.0,
        }));
        let buf = goo.render(1.0, WIDTH as u32, HEIGHT as u32);
        let at = |x: f32, y: f32| buf.as_slice()[y as usize * WIDTH as usize + x as usize];
        let (l, r) = (at(px + 0.5, py + h / 2.0), at(px + w - 0.5, py + h / 2.0));
        assert_ne!((l.r, l.g, l.b), (r.r, r.g, r.b));
        assert!(!goo.set_border(goo.border));
    }

    #[test]
    fn an_upright_pill_opens_at_least_as_tall_as_it_was() {
        let hover = shape_for(Pose::Hover, Look::Pill, Anchor::Right);
        let open = shape_for(Pose::open(130.0), Look::Pill, Anchor::Right);
        assert!(open.h >= hover.h, "{} < {}", open.h, hover.h);
        assert_eq!(
            shape_for(Pose::open(130.0), Look::Pill, Anchor::Top).h,
            130.0
        );
    }
}
