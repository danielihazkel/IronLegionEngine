//! The sprite generator (T4-041, Agent Interface Spec §8.2): a figure, a
//! mount or a vehicle as a small posed model, drawn once per facing and
//! frame, and the block and the emblem, which are flat.
//!
//! A model is points in millimetres in the figure's own frame (`r` to its
//! right, `f` forward, `z` up). A frame turns the model to its facing,
//! projects it as the game's camera does (the ground's depth at half its
//! length, 30 pixels a metre) and paints its parts back to front as
//! polygons ([`crate::paint`]). A part is a thick line between two joints,
//! a ball, or a flat plate; the dark rim each gets keeps an arm apart from
//! the chest it crosses. Integers only.

use crate::look::{
    ArmourKind, Blocks, Build, Charge, DARK_WOOD, Device, Emblem, FieldShape, Figure, HelmetShape,
    Mount, Palette, ShieldShape, Vehicle, WeaponKind,
};
use crate::paint::{Hi, P, Paint, Pattern, SS, ellipse, grown, isqrt};
use crate::raster::{Rgb, TURN, UNIT, sin_cos};
use crate::recipe::{Kind, PORTRAIT_ROW, SpriteRecipe};
use crate::rgba::Image;

/// A point of a model, millimetres: right, forward, up.
type V3 = [i32; 3];

fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

/// `a` moved `t` per mille of the way to `b`.
fn lerp(a: V3, b: V3, t: i32) -> V3 {
    let l = |x: i32, y: i32| x + (y - x) * t / 1000;
    [l(a[0], b[0]), l(a[1], b[1]), l(a[2], b[2])]
}

/// `v` at the length `len`.
fn scaled(v: V3, len: i32) -> V3 {
    let d = isqrt(v.iter().map(|c| i64::from(*c) * i64::from(*c)).sum()).max(1);
    v.map(|c| (i64::from(c) * i64::from(len) / d) as i32)
}

/// `h` times `per_mille` of a height.
fn pm(h: i32, per_mille: i32) -> i32 {
    h * per_mille / 1000
}

/// How a model falls in `die`: about the ground line, backward or on its
/// side, moved so that it lies around its ground position.
#[derive(Clone, Copy)]
struct Tilt {
    /// 0 upright, 256 flat.
    angle: i32,
    sideways: bool,
    /// How far the lying model is moved back along its length.
    shift: i32,
    /// The height of a lying part's middle above the ground.
    lift: i32,
}

/// A frame's camera on a model: the facing, the scale, the ground pixel.
struct View {
    sin: i64,
    cos: i64,
    /// The ground position in sub-samples.
    origin: P,
    /// Sub-samples a millimetre, as a fraction.
    num: i64,
    den: i64,
    tilt: Option<Tilt>,
}

enum Shape {
    Stroke(P, P, i32),
    Poly(Vec<P>),
    /// Two contours: a ring.
    Ring(Vec<P>, Vec<P>),
}

struct Item {
    depth: i64,
    shape: Shape,
    paint: Paint,
    pattern: Pattern,
    rim: bool,
}

/// The parts of one frame, to be painted far to near.
struct Scene {
    view: View,
    items: Vec<Item>,
}

/// The darker line around a part, in sub-samples, and its brightness.
const RIM: i32 = 2;
const RIM_SHADE: u32 = 50;
/// The least radius of a line without a rim, in sub-samples.
const THIN: i32 = 3;

impl View {
    fn turned(&self, p: V3) -> V3 {
        let Some(t) = self.tilt else {
            return p;
        };
        let (s, c) = sin_cos(t.angle);
        let (s, c, u) = (i64::from(s), i64::from(c), i64::from(UNIT));
        let (r, f, z) = (i64::from(p[0]), i64::from(p[1]), i64::from(p[2]));
        let (shift, lift) = (i64::from(t.shift) * s / u, i64::from(t.lift) * s / u);
        if t.sideways {
            let (r2, z2) = ((r * c + z * s) / u - shift, (z * c - r * s) / u + lift);
            [r2 as i32, p[1], z2.max(20) as i32]
        } else {
            let (f2, z2) = ((f * c - z * s) / u + shift, (f * s + z * c) / u + lift);
            [p[0], f2 as i32, z2.max(20) as i32]
        }
    }

    /// Where a point of the model is in the frame, and how far away.
    fn at(&self, p: V3) -> (P, i64) {
        let p = self.turned(p);
        let (r, f, z) = (i64::from(p[0]), i64::from(p[1]), i64::from(p[2]));
        let wx = (f * self.cos + r * self.sin) / i64::from(UNIT);
        let wy = (f * self.sin - r * self.cos) / i64::from(UNIT);
        let round = |v: i64, den: i64| (v * self.num + den / 2).div_euclid(den);
        let x = i64::from(self.origin.0) + round(wx, self.den);
        let y = i64::from(self.origin.1) - round(wy + 2 * z, 2 * self.den);
        ((x as i32, y as i32), wy)
    }

    fn len(&self, mm: i32) -> i32 {
        ((i64::from(mm) * self.num + self.den / 2) / self.den).max(1) as i32
    }
}

impl Scene {
    fn new(view: View) -> Self {
        Self {
            view,
            items: Vec::new(),
        }
    }

    fn push(&mut self, depth: i64, shape: Shape, paint: Paint, pattern: Pattern, rim: bool) {
        self.items.push(Item {
            depth,
            shape,
            paint,
            pattern,
            rim,
        });
    }

    /// A thick line between two joints.
    fn limb(&mut self, a: V3, b: V3, r: i32, paint: Paint) {
        self.limb_with(a, b, r, paint, Pattern::Flat, true);
    }

    fn limb_with(&mut self, a: V3, b: V3, r: i32, paint: Paint, pattern: Pattern, rim: bool) {
        let ((pa, da), (pb, db)) = (self.view.at(a), self.view.at(b));
        // A line without a rim is a shaft or a string: never so thin that
        // the outline pass, which keeps half-covered pixels, breaks it.
        let r = self.view.len(r).max(if rim { 1 } else { THIN });
        self.push((da + db) / 2, Shape::Stroke(pa, pb, r), paint, pattern, rim);
    }

    fn ball(&mut self, c: V3, r: i32, paint: Paint) {
        self.limb(c, c, r, paint);
    }

    /// A flat plate: `outline` in per cent of the half axes `u` and `v`
    /// around `c`.
    fn plate(&mut self, c: V3, u: V3, v: V3, outline: &[(i32, i32)], paint: Paint, rim: bool) {
        let points = self.plate_points(c, u, v, outline);
        let depth = self.view.at(c).1;
        self.push(depth, Shape::Poly(points), paint, Pattern::Flat, rim);
    }

    fn plate_points(&self, c: V3, u: V3, v: V3, outline: &[(i32, i32)]) -> Vec<P> {
        outline
            .iter()
            .map(|(x, y)| {
                let p = [0, 1, 2].map(|i| c[i] + (u[i] * x + v[i] * y) / 100);
                self.view.at(p).0
            })
            .collect()
    }

    /// A flat polygon through points of the model.
    fn poly(&mut self, points: &[V3], paint: Paint) {
        let at: Vec<(P, i64)> = points.iter().map(|p| self.view.at(*p)).collect();
        let depth = at.iter().map(|a| a.1).sum::<i64>() / at.len().max(1) as i64;
        let points = at.into_iter().map(|a| a.0).collect();
        self.push(depth, Shape::Poly(points), paint, Pattern::Flat, true);
    }

    /// Paints the parts, the farthest first; parts equally far keep the
    /// order they were given in.
    fn paint(mut self, hi: &mut Hi) {
        self.items.sort_by_key(|item| std::cmp::Reverse(item.depth));
        for item in &self.items {
            let dark = item.paint.shade(RIM_SHADE);
            match &item.shape {
                Shape::Stroke(a, b, r) => {
                    if item.rim {
                        hi.stroke(*a, *b, r + RIM, dark, Pattern::Flat);
                    }
                    hi.stroke(*a, *b, *r, item.paint, item.pattern);
                }
                Shape::Poly(points) => {
                    if item.rim {
                        hi.fill(&[&grown(points, RIM)], dark, Pattern::Flat);
                    }
                    hi.fill(&[points], item.paint, item.pattern);
                }
                Shape::Ring(outer, inner) => {
                    hi.fill(&[&grown(outer, RIM)], dark, Pattern::Flat);
                    hi.fill(&[outer, inner], item.paint, item.pattern);
                }
            }
        }
    }
}

/// Unit circle as a plate outline.
fn round_outline() -> Vec<(i32, i32)> {
    (0..16)
        .map(|i| {
            let (s, c) = sin_cos(i * TURN / 16);
            (c * 100 / UNIT, s * 100 / UNIT)
        })
        .collect()
}

/// The frame of a state and what it is of: the state, the frame's index
/// and how many the state has.
#[derive(Clone, Copy)]
struct Moment<'a> {
    state: &'a str,
    frame: u32,
    of: u32,
}

impl Moment<'_> {
    /// How far through the state: 0 to 1000 (a single frame is the middle).
    fn t(self) -> i32 {
        if self.of <= 1 {
            500
        } else {
            (self.frame * 1000 / (self.of - 1)) as i32
        }
    }

    /// The walk's phase in 1/1024 of a stride; 0 when standing.
    fn stride(self) -> Option<i32> {
        (self.state == "walk").then(|| (self.frame * TURN as u32 / self.of.max(1)) as i32)
    }

    fn tilt(self, sideways: bool, shift: i32, lift: i32) -> Option<Tilt> {
        (self.state == "die").then(|| Tilt {
            angle: ((self.frame + 1) * 256 / self.of.max(1)) as i32,
            sideways,
            shift,
            lift,
        })
    }
}

/// How a weapon is used, which decides the attack.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Class {
    None,
    Swing,
    Thrust,
    Throw,
    Bow,
    Sling,
}

fn class(kind: Option<WeaponKind>) -> Class {
    match kind {
        None => Class::None,
        Some(WeaponKind::Sword | WeaponKind::Axe | WeaponKind::Club) => Class::Swing,
        Some(WeaponKind::Spear | WeaponKind::Pike | WeaponKind::Lance) => Class::Thrust,
        Some(WeaponKind::Javelin) => Class::Throw,
        Some(WeaponKind::Bow) => Class::Bow,
        Some(WeaponKind::Sling) => Class::Sling,
    }
}

/// Where the limbs are in a frame, relative to the middle of the
/// shoulders (hands) and to the standing place (feet).
struct Pose {
    /// Each foot's forward offset and lift: left, right.
    feet: [(i32, i32); 2],
    /// How far the body sinks in the stride.
    bob: i32,
    /// How far the shoulders lean forward.
    lean: i32,
    hand_r: V3,
    hand_l: V3,
    /// The weapon's direction from the right hand.
    dir: V3,
    /// A drawn bow's string is pulled to the right hand.
    drawn: bool,
}

fn pose(m: Moment<'_>, class: Class, h: i32, s: i32) -> Pose {
    let mut p = Pose {
        feet: [(0, 0), (0, 0)],
        bob: 0,
        lean: 0,
        hand_r: [s + 50, 70, -pm(h, 300)],
        hand_l: [-s - 30, 90, -pm(h, 270)],
        dir: match class {
            Class::Swing => [60, 330, 940],
            Class::Sling => [0, 100, -990],
            _ => [0, 70, 1000],
        },
        drawn: false,
    };
    if class == Class::Bow {
        // The bow is carried upright in the left hand.
        p.hand_l = [-s - 40, 160, -pm(h, 200)];
    }
    if let Some(a) = m.stride() {
        let (sin, cos) = sin_cos(a);
        let swing =
            |amount: i32, v: i32| (i64::from(amount) * i64::from(v) / i64::from(UNIT)) as i32;
        let (reach, lift) = (pm(h, 100), pm(h, 45));
        p.feet = [
            (swing(reach, sin), swing(lift, cos).max(0)),
            (swing(reach, -sin), swing(lift, -cos).max(0)),
        ];
        p.bob = swing(pm(h, 14), sin).abs();
        p.hand_r[1] -= swing(45, sin);
        p.hand_l[1] += swing(45, sin);
    }
    if m.state == "attack" {
        let t = m.t();
        p.feet = [(pm(h, 80), 0), (-pm(h, 60), 0)];
        p.lean = 70 * t / 1000;
        match class {
            Class::None => {}
            Class::Swing => {
                p.hand_r = lerp([s + 60, -60, pm(h, 120)], [s + 20, 330, -pm(h, 200)], t);
                p.dir = lerp([100, -450, 900], [0, 950, -300], t);
            }
            Class::Thrust => {
                p.hand_r = lerp([s + 40, -160, -pm(h, 120)], [s + 40, 240, -pm(h, 120)], t);
                p.dir = [0, 1000, 60];
            }
            Class::Throw => {
                p.hand_r = lerp([s + 50, -200, pm(h, 130)], [s + 50, 280, pm(h, 80)], t);
                p.dir = lerp([0, 950, 300], [0, 970, -220], t);
            }
            Class::Bow => {
                p.hand_l = [-40, 420, -pm(h, 20)];
                let last = m.of > 1 && m.frame + 1 == m.of;
                p.drawn = !last;
                p.hand_r = if last {
                    [60, 150, -pm(h, 30)]
                } else {
                    lerp([40, 300, -pm(h, 20)], [80, 20, 0], t)
                };
            }
            Class::Sling => {
                let (sin, cos) = sin_cos(t * TURN / 1000);
                p.hand_r = [s * 6 / 10, 0, pm(h, 200)];
                p.dir = [cos * 1000 / UNIT, sin * 1000 / UNIT, 150];
            }
        }
    }
    p
}

/// A person at `at`: standing on it, or seated with the hips on it.
fn person(sc: &mut Scene, fig: &Figure, pal: &Palette, m: Moment<'_>, at: V3, seated: bool) {
    let h = fig.height_cm as i32 * 10;
    let (s, hw, arm, leg) = match fig.build {
        Build::Slim => (pm(h, 115), pm(h, 70), pm(h, 30), pm(h, 40)),
        Build::Medium => (pm(h, 130), pm(h, 80), pm(h, 34), pm(h, 46)),
        Build::Heavy => (pm(h, 150), pm(h, 95), pm(h, 40), pm(h, 54)),
    };
    let weapon = fig.weapon.as_ref();
    let pose = pose(m, class(weapon.map(|w| w.kind)), h, s);
    let skin = pal.paint(&fig.body.skin);
    let tunic = fig.clothing.as_ref().map(|c| pal.paint(&c.tunic));
    let legs = fig
        .clothing
        .as_ref()
        .and_then(|c| c.legs.as_ref())
        .map_or(skin, |c| pal.paint(c));
    let armour = fig.armour.as_ref().map(|a| (a.kind, pal.paint(&a.colour)));
    let hip_z = at[2] + if seated { 0 } else { pm(h, 500) - pose.bob };
    let up = |z: i32| hip_z + pm(h, z);
    let p = |r: i32, f: i32, z: i32| [at[0] + r, at[1] + f, z];
    let sc_mid = [at[0], at[1] + pose.lean, up(290)];

    // The cloak hangs behind the back.
    if let Some(cloak) = &fig.cloak {
        let c = pal.paint(&cloak.colour);
        sc.limb(
            p(0, -pm(h, 85), up(290)),
            p(0, -pm(h, 120), up(-110)),
            pm(h, 112),
            c,
        );
    }
    // The legs.
    for (side, foot) in [(-1, pose.feet[0]), (1, pose.feet[1])] {
        let hip = p(side * hw, 0, hip_z);
        let (knee, end) = if seated {
            (
                p(side * (hw + 250), pm(h, 200), hip_z - pm(h, 110)),
                p(side * (hw + 290), pm(h, 110), hip_z - pm(h, 430)),
            )
        } else {
            let end = p(side * hw, foot.0, at[2] + foot.1 + leg);
            let bend = pm(h, 25) + foot.1 * 8 / 10;
            (
                [hip[0], (hip[1] + end[1]) / 2 + bend, (hip[2] + end[2]) / 2],
                end,
            )
        };
        sc.limb(hip, knee, leg, legs);
        sc.limb(knee, end, leg * 9 / 10, legs);
        if let Some(g) = fig.armour.as_ref().and_then(|a| a.greaves.as_ref()) {
            sc.limb(knee, end, leg * 9 / 10 + 8, pal.paint(g));
        }
    }
    // The torso: bare, in the tunic, under the armour.
    let cloth = tunic.unwrap_or(skin);
    let (chest, pattern) = match armour {
        Some((ArmourKind::Mail, c)) => (c, Pattern::Speckle),
        Some((ArmourKind::Scale, c)) => (c, Pattern::Rows),
        Some((_, c)) => (c, Pattern::Flat),
        None => (cloth, Pattern::Flat),
    };
    if tunic.is_some() && !seated {
        sc.limb(p(0, 0, up(0)), p(0, 0, up(-100)), pm(h, 104), cloth);
    }
    if let Some((ArmourKind::Linen, c)) = armour {
        sc.limb_with(
            p(0, 0, up(10)),
            p(0, 0, up(-60)),
            pm(h, 108),
            c,
            Pattern::Columns,
            true,
        );
    }
    let lean = pose.lean;
    sc.limb_with(
        p(0, 0, up(30)),
        p(0, lean, up(250)),
        pm(h, 96),
        chest,
        pattern,
        true,
    );
    sc.limb_with(
        add(sc_mid, [-s, 0, 0]),
        add(sc_mid, [s, 0, 0]),
        pm(h, 44),
        chest,
        pattern,
        true,
    );
    if let Some((ArmourKind::Plate, c)) = armour {
        sc.limb_with(
            p(0, pm(h, 92), up(80)),
            p(0, lean + pm(h, 92), up(230)),
            pm(h, 22),
            c.shade(130),
            Pattern::Flat,
            false,
        );
    }
    // The head.
    let head_r = pm(h, 85);
    let head = p(0, lean, up(415));
    sc.limb(p(0, lean, up(290)), head, pm(h, 36), skin);
    if let Some(hair) = &fig.body.hair
        && fig.helmet.is_none()
    {
        let c = pal.paint(hair);
        sc.ball(
            add(head, [0, -head_r * 3 / 10, head_r * 2 / 10]),
            head_r + 10,
            c,
        );
    }
    sc.ball(head, head_r, skin);
    if let Some(helmet) = &fig.helmet {
        let c = pal.paint(&helmet.colour);
        let crest = pal.or(&helmet.crest, c);
        let top = |f: i32, z: i32| add(head, [0, head_r * f / 100, head_r * z / 100]);
        match helmet.shape {
            HelmetShape::Cap => sc.ball(top(-15, 55), head_r * 85 / 100, c),
            HelmetShape::Hood => {
                sc.limb(top(-20, -120), top(-15, 10), head_r * 105 / 100, c);
            }
            _ => sc.ball(top(-25, 40), head_r + 4, c),
        }
        match helmet.shape {
            HelmetShape::Conical => {
                sc.limb(top(-20, 90), top(-10, 150), head_r / 2, c);
                sc.ball(top(-10, 195), head_r * 3 / 10, c);
            }
            HelmetShape::Crested => {
                let arc = [top(-135, 60), top(-70, 150), top(40, 160), top(95, 105)];
                for w in arc.windows(2) {
                    sc.limb(w[0], w[1], head_r * 22 / 100, crest);
                }
            }
            HelmetShape::Plumed => {
                sc.limb(top(-25, 110), top(-40, 215), head_r * 30 / 100, crest);
                sc.ball(top(-40, 225), head_r * 38 / 100, crest);
            }
            _ => {}
        }
    }
    // The arms, the left with the shield, the right with the weapon.
    let (hand_l, hand_r) = (add(sc_mid, pose.hand_l), add(sc_mid, pose.hand_r));
    for (side, hand) in [(-1, hand_l), (1, hand_r)] {
        let shoulder = add(sc_mid, [side * s, 0, 0]);
        let elbow = add(lerp(shoulder, hand, 500), [side * 30, -40, -20]);
        sc.limb(shoulder, elbow, arm, tunic.unwrap_or(skin));
        sc.limb(elbow, hand, arm * 9 / 10, skin);
    }
    if let Some(shield) = &fig.shield {
        let (half, low, outline): ((i32, i32), i32, Vec<(i32, i32)>) = match shield.shape {
            ShieldShape::Round => ((450, 450), 40, round_outline()),
            ShieldShape::Oval => ((330, 500), 0, round_outline()),
            ShieldShape::Scutum => (
                (330, 560),
                -60,
                vec![
                    (-100, -85),
                    (-75, -100),
                    (75, -100),
                    (100, -85),
                    (100, 85),
                    (75, 100),
                    (-75, 100),
                    (-100, 85),
                ],
            ),
            ShieldShape::Crescent => (
                (310, 250),
                60,
                vec![
                    (-100, 30),
                    (-65, 80),
                    (-30, 40),
                    (0, 30),
                    (30, 40),
                    (65, 80),
                    (100, 30),
                    (80, -50),
                    (40, -90),
                    (0, -100),
                    (-40, -90),
                    (-80, -50),
                ],
            ),
            ShieldShape::Kite => (
                (300, 560),
                -40,
                vec![
                    (-100, 60),
                    (-60, 100),
                    (60, 100),
                    (100, 60),
                    (55, -30),
                    (0, -100),
                    (-55, -30),
                ],
            ),
        };
        // Held before the left arm and turned a little outward, so that
        // no facing sees it edge on.
        let c = add(hand_l, [-40, 70, low]);
        let (u, v) = ([half.0 * 82 / 100, half.0 * 57 / 100, 0], [0, 0, half.1]);
        let face = pal.paint(&shield.colour);
        match &shield.rim {
            Some(rim) => {
                sc.plate(c, u, v, &outline, pal.paint(rim), true);
                let inner = |a: V3| a.map(|x| x * 80 / 100);
                sc.plate(c, inner(u), inner(v), &outline, face, false);
            }
            None => sc.plate(c, u, v, &outline, face, true),
        }
        if let Some(boss) = &shield.boss {
            sc.ball(add(c, [-25, 35, 0]), 75, pal.paint(boss));
        }
    }
    let Some(weapon) = weapon else {
        return;
    };
    let len = weapon.length_cm.unwrap_or(weapon.kind.length_cm()) as i32 * 10;
    // A falling soldier lets go of a weapon longer than himself: lying
    // beside him it would reach out of the frame.
    if m.state == "die" && len > h {
        return;
    }
    let dir = |mm: i32| scaled(pose.dir, mm);
    let (metal, wood) = (
        pal.paint(&weapon.colour),
        pal.or(&weapon.shaft, Paint::of(DARK_WOOD)),
    );
    let mut thin = |a: V3, b: V3, r: i32, paint: Paint| {
        sc.limb_with(a, b, r, paint, Pattern::Flat, false);
    };
    match weapon.kind {
        WeaponKind::Spear | WeaponKind::Pike | WeaponKind::Lance | WeaponKind::Javelin => {
            let grip = match weapon.kind {
                WeaponKind::Pike => 30,
                WeaponKind::Javelin => 50,
                _ => 45,
            };
            let mut butt = add(hand_r, dir(-len * grip / 100));
            let mut tip = add(hand_r, dir(len * (100 - grip) / 100));
            // A shaft at rest stands on the ground.
            let sunk = at[2] - butt[2];
            if sunk > 0 && !seated {
                butt[2] += sunk;
                tip[2] += sunk;
            }
            thin(butt, tip, 17, wood);
            thin(add(tip, dir(-170)), tip, 30, metal);
        }
        WeaponKind::Sword => {
            thin(add(hand_r, dir(70)), add(hand_r, dir(len)), 26, metal);
            thin(hand_r, add(hand_r, dir(60)), 36, wood);
        }
        WeaponKind::Axe => {
            thin(
                add(hand_r, dir(-len / 5)),
                add(hand_r, dir(len * 4 / 5)),
                18,
                wood,
            );
            thin(
                add(hand_r, dir(len * 6 / 10)),
                add(hand_r, dir(len * 78 / 100)),
                70,
                metal,
            );
        }
        WeaponKind::Club => {
            thin(
                add(hand_r, dir(-len / 7)),
                add(hand_r, dir(len / 2)),
                20,
                wood,
            );
            thin(
                add(hand_r, dir(len / 2)),
                add(hand_r, dir(len * 85 / 100)),
                42,
                metal,
            );
        }
        WeaponKind::Sling => {
            thin(hand_r, add(hand_r, dir(len * 7 / 10)), 9, wood);
            thin(
                add(hand_r, dir(len * 7 / 10)),
                add(hand_r, dir(len * 7 / 10)),
                34,
                metal,
            );
        }
        WeaponKind::Bow => {
            let stave = [
                add(hand_l, [0, -40, len / 2]),
                add(hand_l, [0, 40, len / 4]),
                add(hand_l, [0, 40, -len / 4]),
                add(hand_l, [0, -40, -len / 2]),
            ];
            for w in stave.windows(2) {
                thin(w[0], w[1], 18, metal);
            }
            let string = Paint::of([40, 34, 28]);
            if pose.drawn {
                thin(stave[0], hand_r, 7, string);
                thin(hand_r, stave[3], 7, string);
                thin(hand_r, add(hand_l, [0, 180, 0]), 10, wood);
            } else {
                thin(stave[0], stave[3], 7, string);
            }
        }
    }
}

/// A horse with its middle over `at`.
fn horse(sc: &mut Scene, mount: &Mount, pal: &Palette, m: Moment<'_>, at: V3) {
    let coat = pal.paint(&mount.coat);
    let mane = pal.or(&mount.mane, coat.shade(60));
    let p = |r: i32, f: i32, z: i32| add(at, [r, f, z]);
    let (sin, cos) = m.stride().map_or((0, 0), sin_cos);
    let swing = |amount: i32, v: i32| (i64::from(amount) * i64::from(v) / i64::from(UNIT)) as i32;
    // The legs go in diagonal pairs.
    for (r, f, phase) in [
        (-170, 480, 1),
        (170, 480, -1),
        (-170, -520, -1),
        (170, -520, 1),
    ] {
        let (reach, lift) = (swing(200, sin * phase), swing(120, cos * phase).max(0));
        let knee = p(r, f + reach / 2 + lift / 2, 470 + lift / 2);
        sc.limb(p(r, f, 900), knee, 88, coat);
        sc.limb(knee, p(r, f + reach, 60 + lift), 62, coat);
    }
    sc.limb(p(0, -900, 1250), p(0, -1020, 650), 62, mane);
    sc.limb(p(0, -560, 1120), p(0, 520, 1150), 345, coat);
    if let Some(trappings) = &mount.trappings {
        sc.limb(p(0, -200, 1165), p(0, 170, 1175), 358, pal.paint(trappings));
    }
    sc.limb(p(0, 520, 1500), p(0, 800, 1860), 66, mane);
    sc.limb(p(0, 620, 1330), p(0, 900, 1740), 175, coat);
    sc.limb(p(0, 920, 1790), p(0, 1220, 1570), 108, coat);
}

/// A chariot, its team and its crew.
fn chariot(sc: &mut Scene, vehicle: &Vehicle, pal: &Palette, m: Moment<'_>) {
    let body = pal.paint(&vehicle.body);
    let trim = pal.or(&vehicle.trim, body);
    let wheels = pal.or(&vehicle.wheels, Paint::of(DARK_WOOD));
    let n = vehicle.team.count as i32;
    for i in 0..n {
        let r = (2 * i - (n - 1)) * 320;
        horse(sc, &vehicle.team.mount, pal, m, [r, 750, 0]);
    }
    sc.limb([0, -1050, 620], [0, 800, 1000], 32, wheels);
    let circle = round_outline();
    for side in [-1, 1] {
        let c = [side * 540, -1450, 450];
        let (u, v) = ([0, 450, 0], [0, 0, 450]);
        let outer = sc.plate_points(c, u, v, &circle);
        let inner = sc.plate_points(c, [0, 300, 0], [0, 0, 300], &circle);
        let depth = sc.view.at(c).1;
        sc.push(
            depth,
            Shape::Ring(outer, inner),
            wheels,
            Pattern::Flat,
            true,
        );
        sc.limb(add(c, [0, -420, 0]), add(c, [0, 420, 0]), 30, wheels);
        sc.limb(add(c, [0, 0, -420]), add(c, [0, 0, 420]), 30, wheels);
        // The car's side.
        let x = side * 430;
        sc.poly(
            &[
                [x, -1100, 450],
                [x, -1800, 450],
                [x, -1800, 850],
                [x, -1100, 1050],
            ],
            body,
        );
    }
    sc.poly(
        &[
            [-430, -1100, 450],
            [430, -1100, 450],
            [430, -1100, 1050],
            [-430, -1100, 1050],
        ],
        trim,
    );
    let crew = vehicle.crew.len() as i32;
    for (i, figure) in vehicle.crew.iter().enumerate() {
        let r = (2 * i as i32 - (crew - 1)) * 170;
        let f = if i == 0 { -1320 } else { -1500 };
        person(sc, figure, pal, m, [r, f, 450], false);
    }
}

/// What a frame is scaled by: sub-samples a millimetre.
#[derive(Clone, Copy)]
struct Scale {
    num: i64,
    den: i64,
}

/// A sheet is drawn at 30 pixels a metre.
const SHEET: Scale = Scale {
    num: 30 * SS as i64,
    den: 1000,
};

/// Draws one frame of a drawn kind.
fn frame(
    recipe: &SpriteRecipe,
    pal: &Palette,
    m: Moment<'_>,
    row: u32,
    size: [u32; 2],
    origin: [i32; 2],
    scale: Scale,
) -> (Image, Vec<u8>, bool) {
    let (sin, cos) = sin_cos(row as i32 * TURN / 8);
    let tall = recipe
        .figure
        .as_ref()
        .map_or(1700, |f| f.height_cm as i32 * 10);
    let tilt = match recipe.kind {
        Kind::Figure => m.tilt(false, tall / 2, 90),
        Kind::Mounted => m.tilt(true, 1150, 300),
        _ => m.tilt(true, 1150, 450),
    };
    let mut sc = Scene::new(View {
        sin: i64::from(sin),
        cos: i64::from(cos),
        origin: (origin[0] * SS, origin[1] * SS),
        num: scale.num,
        den: scale.den,
        tilt,
    });
    match recipe.kind {
        Kind::Figure => {
            if let Some(figure) = &recipe.figure {
                person(&mut sc, figure, pal, m, [0, 0, 0], false);
            }
        }
        Kind::Mounted => {
            if let (Some(mount), Some(rider)) = (&recipe.mount, &recipe.rider) {
                horse(&mut sc, mount, pal, m, [0, 0, 0]);
                person(&mut sc, rider, pal, m, [0, -40, 1500], true);
            }
        }
        Kind::Vehicle => {
            if let Some(vehicle) = &recipe.vehicle {
                chariot(&mut sc, vehicle, pal, m);
            }
        }
        _ => {}
    }
    let mut hi = Hi::new(size[0], size[1]);
    sc.paint(&mut hi);
    hi.finish(recipe.outline_rgb())
}

/// The far tier's block: an inset edge, a flat body and a lighter band
/// along the top rows, which the renderer maps to the regiment's front.
fn block(blocks: &Blocks, pal: &Palette, size: [u32; 2]) -> Image {
    const INSET: u32 = 2;
    const EDGE: u32 = 2;
    const BAND: u32 = 6;
    let (w, h) = (size[0], size[1]);
    let colour = |c: &str, alpha: u8| {
        let [r, g, b] = pal.paint(c).rgb;
        [r, g, b, alpha]
    };
    let mut image = Image::new(w, h);
    for y in INSET..h.saturating_sub(INSET) {
        for x in INSET..w.saturating_sub(INSET) {
            let on_edge = x < INSET + EDGE
                || x >= w - INSET - EDGE
                || y < INSET + EDGE
                || y >= h - INSET - EDGE;
            let px = if on_edge {
                colour(&blocks.edge, 255)
            } else if y < INSET + EDGE + BAND {
                colour(&blocks.band, 235)
            } else {
                colour(&blocks.body, 235)
            };
            image.put(x, y, px);
        }
    }
    image
}

/// A star of `points` points between the radii `r` and `inner`.
fn star(c: P, r: i32, inner: i32, points: i32) -> Vec<P> {
    (0..points * 2)
        .map(|i| {
            let (s, co) = sin_cos(i * TURN / (points * 2) - TURN / 4);
            let rad = i64::from(if i % 2 == 0 { r } else { inner });
            (
                c.0 + (rad * i64::from(co) / i64::from(UNIT)) as i32,
                c.1 + (rad * i64::from(s) / i64::from(UNIT)) as i32,
            )
        })
        .collect()
}

/// A faction's device: a field with its charges, flat.
fn emblem(
    emblem: &Emblem,
    pal: &Palette,
    size: [u32; 2],
    outline: Option<Rgb>,
) -> (Image, Vec<u8>, bool) {
    let mut hi = Hi::new(size[0], size[1]);
    let c = (size[0] as i32 * SS / 2, size[1] as i32 * SS / 2);
    let full = size[0].min(size[1]) as i32 * SS * 44 / 100;
    let at = |r: i32, pts: &[(i32, i32)]| -> Vec<P> {
        pts.iter()
            .map(|(x, y)| (c.0 + r * x / 100, c.1 + r * y / 100))
            .collect()
    };
    let field = |r: i32| match emblem.field.shape {
        FieldShape::Disc => ellipse(c, r, r),
        FieldShape::Square => at(r, &[(-92, -92), (92, -92), (92, 92), (-92, 92)]),
        FieldShape::Shield => at(
            r,
            &[
                (-90, -100),
                (90, -100),
                (90, 10),
                (55, 70),
                (0, 100),
                (-55, 70),
                (-90, 10),
            ],
        ),
        FieldShape::Banner => at(
            r,
            &[(-75, -100), (75, -100), (75, 100), (0, 65), (-75, 100)],
        ),
    };
    let ground = pal.paint(&emblem.field.colour);
    match &emblem.field.rim {
        Some(rim) => {
            hi.fill(&[&field(full)], pal.paint(rim), Pattern::Flat);
            hi.fill(&[&field(full * 86 / 100)], ground, Pattern::Flat);
        }
        None => hi.fill(&[&field(full)], ground, Pattern::Flat),
    }
    for Charge {
        device,
        colour,
        size_pct,
    } in &emblem.charges
    {
        let r = full * 78 / 100 * *size_pct as i32 / 100;
        let paint = pal.paint(colour);
        let mut fill = |contours: &[&[P]], paint: Paint| hi.fill(contours, paint, Pattern::Flat);
        match device {
            Device::Disc => fill(&[&ellipse(c, r, r)], paint),
            Device::Ring => fill(
                &[&ellipse(c, r, r), &ellipse(c, r * 65 / 100, r * 65 / 100)],
                paint,
            ),
            Device::Star => fill(&[&star(c, r, r * 42 / 100, 5)], paint),
            Device::Sun => {
                fill(&[&star(c, r, r * 62 / 100, 12)], paint);
            }
            Device::Cross => {
                fill(
                    &[&at(r, &[(-22, -100), (22, -100), (22, 100), (-22, 100)])],
                    paint,
                );
                fill(
                    &[&at(r, &[(-100, -22), (100, -22), (100, 22), (-100, 22)])],
                    paint,
                );
            }
            Device::Chevron => fill(
                &[&at(
                    r,
                    &[
                        (-100, 40),
                        (0, -60),
                        (100, 40),
                        (100, 85),
                        (0, -15),
                        (-100, 85),
                    ],
                )],
                paint,
            ),
            Device::Bars => {
                for y in [-70, -12, 46] {
                    fill(
                        &[&at(
                            r,
                            &[(-100, y), (100, y), (100, y + 26), (-100, y + 26)],
                        )],
                        paint,
                    );
                }
            }
            Device::Crescent => {
                fill(&[&ellipse(c, r, r)], paint);
                let bite = (c.0 + r * 32 / 100, c.1 - r * 12 / 100);
                fill(&[&ellipse(bite, r * 82 / 100, r * 82 / 100)], ground);
            }
            Device::Wreath => {
                fill(
                    &[&ellipse(c, r, r), &ellipse(c, r * 72 / 100, r * 72 / 100)],
                    paint,
                );
                fill(
                    &[&at(r, &[(-22, -110), (22, -110), (22, -55), (-22, -55)])],
                    ground,
                );
            }
            Device::Tower => fill(
                &[&at(
                    r,
                    &[
                        (-60, 100),
                        (-60, -55),
                        (-80, -55),
                        (-80, -100),
                        (-40, -100),
                        (-40, -70),
                        (-15, -70),
                        (-15, -100),
                        (15, -100),
                        (15, -70),
                        (40, -70),
                        (40, -100),
                        (80, -100),
                        (80, -55),
                        (60, -55),
                        (60, 100),
                    ],
                )],
                paint,
            ),
        }
    }
    hi.finish(outline)
}

/// The frame and the origin that hold every frame of a drawn recipe with a
/// clear pixel on every side: the recipe's own, grown where the figure
/// reaches further and never shrunk. It is what `asset.frame_overflow`
/// tells the author to write (T5-090).
///
/// `None` for a kind that is not drawn frame by frame (blocks, an emblem,
/// packed frames), for a recipe that draws nothing, and for a figure that
/// reaches further from its ground position than eight frames.
pub fn fitting_frame(recipe: &SpriteRecipe) -> Option<([u32; 2], [u32; 2])> {
    if !matches!(recipe.kind, Kind::Figure | Kind::Mounted | Kind::Vehicle) {
        return None;
    }
    let pal = recipe.colours();
    let size = recipe.frame_size();
    let origin = recipe.origin_px();
    let rows = recipe.facings();
    // Drawn again on a canvas with room around the frame: the frame only
    // crops, so what the canvas holds is the whole figure.
    let mut pad = size[0].max(size[1]);
    for _ in 0..4 {
        let canvas = [size[0] + 2 * pad, size[1] + 2 * pad];
        let ground = [origin[0] + pad, origin[1] + pad];
        let mut reach: Option<[u32; 4]> = None;
        let mut touched = false;
        for (state, anim) in recipe.states() {
            for n in 0..anim.frames {
                let m = Moment {
                    state,
                    frame: n,
                    of: anim.frames,
                };
                for row in 0..rows {
                    let (image, _, _) = frame(
                        recipe,
                        &pal,
                        m,
                        row,
                        canvas,
                        ground.map(|v| v as i32),
                        SHEET,
                    );
                    touched |= !image.edges_touched().is_empty();
                    if let Some(b) = image.opaque_box() {
                        reach = Some(match reach {
                            None => b,
                            Some(r) => [
                                r[0].min(b[0]),
                                r[1].min(b[1]),
                                r[2].max(b[2]),
                                r[3].max(b[3]),
                            ],
                        });
                    }
                }
            }
        }
        if touched {
            pad *= 2;
            continue;
        }
        let b = reach?;
        // What the figure needs before and after its ground position, a
        // clear pixel included; a figure that stays on one side of the
        // position needs nothing on the other.
        let need = |ground: u32, low: u32, high: u32| {
            (
                (i64::from(ground) - i64::from(low) + 1).max(0) as u32,
                (i64::from(high) - i64::from(ground) + 2).max(0) as u32,
            )
        };
        let (left, right) = need(ground[0], b[0], b[2]);
        let (top, bottom) = need(ground[1], b[1], b[3]);
        let at = [origin[0].max(left), origin[1].max(top)];
        let fits = [
            at[0] + size[0].saturating_sub(origin[0]).max(right),
            at[1] + size[1].saturating_sub(origin[1]).max(bottom),
        ];
        return Some((fits, at));
    }
    None
}

/// What a recipe draws: the sheet, its team mask when a layer takes the
/// side's colour, and the card icon with its own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Drawn {
    pub sheet: Image,
    pub mask: Option<Vec<u8>>,
    pub icon: Option<(Image, Option<Vec<u8>>)>,
}

/// Draws a recipe of a drawn kind (every kind but `frames`, which is
/// packed; for it the sheet is empty).
pub fn draw(recipe: &SpriteRecipe) -> Drawn {
    let pal = recipe.colours();
    let size = recipe.frame_size();
    let origin = recipe.origin_px().map(|v| v as i32);
    let (columns, rows) = (recipe.columns(), recipe.facings());
    let mut sheet = Image::new(columns * size[0], rows * size[1]);
    let mut mask = vec![0u8; (sheet.width * sheet.height) as usize];
    let mut masked = false;
    let mut lay = |(image, part, any): (Image, Vec<u8>, bool), col: u32, row: u32| {
        let (x0, y0) = (col * size[0], row * size[1]);
        sheet.place(&image, x0, y0);
        for y in 0..size[1] {
            let to = ((y0 + y) * columns * size[0] + x0) as usize;
            let from = (y * size[0]) as usize;
            mask[to..to + size[0] as usize].copy_from_slice(&part[from..from + size[0] as usize]);
        }
        masked |= any;
    };
    match recipe.kind {
        Kind::Frames => {}
        Kind::Blocks => {
            let blocks = recipe.blocks.clone().unwrap_or_default();
            let image = block(&blocks, &pal, size);
            let none = vec![0u8; (size[0] * size[1]) as usize];
            lay((image, none, false), 0, 0);
        }
        Kind::Emblem => {
            if let Some(e) = &recipe.emblem {
                lay(emblem(e, &pal, size, recipe.outline_rgb()), 0, 0);
            }
        }
        Kind::Figure | Kind::Mounted | Kind::Vehicle => {
            let mut col = 0;
            for (state, anim) in recipe.states() {
                for n in 0..anim.frames {
                    let m = Moment {
                        state,
                        frame: n,
                        of: anim.frames,
                    };
                    for row in 0..rows {
                        lay(frame(recipe, &pal, m, row, size, origin, SHEET), col, row);
                    }
                    col += 1;
                }
            }
        }
    }
    let icon = match (recipe.icon, recipe.kind) {
        (Some(icon), Kind::Figure | Kind::Mounted | Kind::Vehicle) => {
            // The idle figure looking south-east, scaled into the square:
            // what the model spans from top to bottom in millimetres, and
            // how far down the square its ground position is (a horse and
            // a team reach toward the camera, below it).
            let (extent, down) = match recipe.kind {
                Kind::Figure => {
                    let figure = recipe.figure.as_ref();
                    let tall = figure.map_or(1700, |f| f.height_cm as i64 * 10);
                    // A spear stands on the ground beside him, taller
                    // than his crest.
                    let shaft = figure.and_then(|f| f.weapon.as_ref()).map_or(0, |w| {
                        i64::from(w.length_cm.unwrap_or(w.kind.length_cm())) * 10 + 60
                    });
                    ((tall * 118 / 100).max(shaft), 91)
                }
                Kind::Mounted => (3900, 86),
                _ => (4400, 80),
            };
            let scale = Scale {
                num: i64::from(icon.size) * i64::from(SS) * 84,
                den: extent * 100,
            };
            let m = Moment {
                state: "idle",
                frame: 0,
                of: 1,
            };
            let s = icon.size as i32;
            let ground = [s / 2, s * down / 100];
            let (image, mask, any) =
                frame(recipe, &pal, m, PORTRAIT_ROW, [icon.size; 2], ground, scale);
            Some((image, any.then_some(mask)))
        }
        _ => None,
    };
    Drawn {
        sheet,
        mask: masked.then_some(mask),
        icon,
    }
}
