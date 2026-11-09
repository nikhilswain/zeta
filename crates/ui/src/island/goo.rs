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
    pub drop_y: f32,
    pub content: f32,
}

pub fn shape_for(pose: Pose) -> Shape {
    let pill = |w: f32, h: f32| Shape {
        w,
        h,
        r: h / 2.0,
        drop_r: 0.0,
        drop_y: TOP + h / 2.0,
        content: 0.0,
    };
    match pose {
        Pose::Rest { wide: false } => pill(150.0, 30.0),
        Pose::Rest { wide: true } => pill(180.0, 30.0),
        Pose::Hover => pill(200.0, 36.0),
        Pose::Drop => Shape {
            drop_r: DROP_R,
            drop_y: TOP + 40.0 + DROP_GAP + DROP_R,
            ..pill(240.0, 40.0)
        },
        Pose::Open { width, height } => Shape {
            r: 28.0,
            content: 1.0,
            ..pill(
                width.clamp(200.0, WIDTH - 2.0 * (MELT + 2.0)),
                height.clamp(60.0, HEIGHT - TOP - 4.0),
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

pub struct Goo {
    pose: Pose,
    // w, h, r, drop_r, drop_y, content
    springs: [Spring; 6],
}

impl Goo {
    pub fn new(pose: Pose) -> Self {
        let t = shape_for(pose);
        Goo {
            pose,
            springs: [
                Spring::new(t.w, 380.0, 25.0),
                Spring::new(t.h, 360.0, 24.0),
                Spring::new(t.r, 360.0, 27.0),
                // The drop is slower, so the goo stretches before it snaps.
                Spring::new(t.drop_r, 240.0, 18.0),
                Spring::new(t.drop_y, 240.0, 18.0),
                Spring::new(t.content, 260.0, 30.0),
            ],
        }
    }

    pub fn pose(&self) -> Pose {
        self.pose
    }

    pub fn set_pose(&mut self, pose: Pose) {
        self.pose = pose;
    }

    fn targets(&self) -> [f32; 6] {
        let t = shape_for(self.pose);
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
            for (spring, target) in self.springs.iter_mut().zip(targets) {
                spring.step(target, h);
            }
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
        let t = shape_for(self.pose);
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
        let s = self.shape();
        let cx = WIDTH / 2.0;
        let pill = round_box(x - cx, y - (TOP + s.h / 2.0), s.w / 2.0, s.h / 2.0, s.r);
        let drop_r = s.drop_r.max(0.0);
        if drop_r < 0.5 {
            return pill;
        }
        let drop = ((x - cx).powi(2) + (y - s.drop_y).powi(2)).sqrt() - drop_r;
        let k = MELT * (drop_r / 12.0).clamp(0.0, 1.0);
        smooth_min(pill, drop, k)
    }

    /// Is the pointer over the island: inside the shape (with a little slack),
    /// or in the strip between the pill and the top of the screen.
    pub fn hit(&self, x: f32, y: f32) -> bool {
        let half = self.shape().w / 2.0;
        let above = y < TOP + 2.0 && (x - WIDTH / 2.0).abs() <= half;
        above || self.field(x, y) < 2.0
    }

    pub fn contains(&self, x: f32, y: f32) -> bool {
        self.field(x, y) < 0.0
    }

    /// The pill's rectangle (x, y, w, h), where content is laid out.
    pub fn pill(&self) -> (f32, f32, f32, f32) {
        let s = self.shape();
        (WIDTH / 2.0 - s.w / 2.0, TOP, s.w, s.h)
    }

    /// Black, antialiased, premultiplied; only the shape's bounds are touched.
    pub fn render(&self, scale: f32, width: u32, height: u32) -> SharedPixelBuffer<Rgba8Pixel> {
        let mut buf = SharedPixelBuffer::<Rgba8Pixel>::new(width, height);
        let s = self.shape();
        let reach = MELT + 2.0;
        let half = s.w / 2.0 + reach;
        let bottom = (TOP + s.h).max(s.drop_y + s.drop_r.max(0.0)) + reach;
        let x0 = ((WIDTH / 2.0 - half) * scale).floor().max(0.0) as u32;
        let x1 = (((WIDTH / 2.0 + half) * scale).ceil() as u32).min(width);
        let y1 = ((bottom * scale).ceil() as u32).min(height);
        let pixels = buf.make_mut_slice();
        let ink = |a: u8| Rgba8Pixel {
            r: 0,
            g: 0,
            b: 0,
            a,
        };
        // Every part of the shape is centred, so each row's ink is one span
        // that only fades at its two ends: work those out, fill the middle.
        for py in 0..y1 {
            let y = (py as f32 + 0.5) / scale;
            let row = &mut pixels[(py * width) as usize..][..width as usize];
            let mut alpha = |px: u32| {
                let x = (px as f32 + 0.5) / scale;
                let coverage = (0.5 - self.field(x, y) * scale).clamp(0.0, 1.0);
                let a = (coverage * 255.0).round() as u8;
                row[px as usize] = ink(a);
                a
            };
            let Some(left) = (x0..x1).find(|&px| alpha(px) == 255) else {
                continue;
            };
            let right = (left + 1..x1)
                .rev()
                .find(|&px| alpha(px) == 255)
                .unwrap_or(left);
            for px in left + 1..right {
                row[px as usize] = ink(255);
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
        let want = shape_for(Pose::open(150.0));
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
        assert_eq!(goo.shape(), shape_for(Pose::Hover));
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
        let rest = shape_for(Pose::Rest { wide: false });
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
}
