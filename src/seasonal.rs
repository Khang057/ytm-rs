//! Seasonal layer: crystal snow drifting over the background, under the pages.
//!
//! Drawn by `shell::background` and Now playing's backdrop, after the art and its shade,
//! so it sits behind everything you read. It keeps its own flakes (one set for the whole
//! window) and runs at 30 fps while it shows.
//!
//! - Depth: each flake has a `z` (0.3..1). Far ones are specks of powder; near ones are
//!   six-armed crystals that turn as they fall and now and then catch the light.
//!   Near flakes are bigger, brighter, faster, and move more with the pointer (parallax).
//! - Pointer: flakes slide away from the cursor, and moving the mouse sideways stirs a
//!   gust of wind that dies down.
//! - Music: the playing song's loudness makes the snow fall faster and swirl more.
//! - Drifts: near flakes that land on the player bar's top edge stay there, and over
//!   minutes build a drift along it, slumping where it gets steep. Brush the pointer
//!   along it and the snow there is thrown up, to fall and settle again. Only in the full
//!   window (not the mini player), and only while the Snow drifts setting is on.
//!
//! On from December 1 to January 15, unless turned off in Settings › Appearance › Snow,
//! where its color can be picked too (kept in `<data dir>/snow`). `YTM_SEASON=snow`
//! forces it on, `YTM_SEASON=off` off.

use std::sync::Mutex;

use egui::{Color32, Painter, Pos2, Rect, Vec2, pos2, vec2};

/// About one flake per this many square points of window, capped.
const AREA_PER_FLAKE: f32 = 5_500.0;
const MAX_FLAKES: usize = 360;
/// From this depth on, a flake is drawn as a crystal.
const CRYSTAL_Z: f32 = 0.55;
/// How far from the cursor flakes are pushed, at z = 1.
const PUSH_RADIUS: f32 = 110.0;
/// The drift, in columns across the bar.
const PILE_BINS: usize = 192;
/// How deep the drift gets, in points.
const PILE_MAX: f32 = 16.0;
/// How far from the pointer the drift is brushed off.
const BRUSH_RADIUS: f32 = 30.0;
/// At most this many thrown flakes in the air at once.
const MAX_LOOSE: usize = 140;

#[derive(Clone, Copy)]
struct Flake {
    pos: Pos2,
    /// 0.3 (far) ..= 1 (near).
    z: f32,
    /// Turn, and how fast it turns (radians a second).
    rot: f32,
    spin: f32,
    /// Sway: phase and how wide.
    phase: f32,
    sway: f32,
    /// Pushed by the cursor; decays.
    kick: Vec2,
    /// Thrown off the drift: gone once it lands, rather than falling again from the top.
    loose: bool,
}

/// The snow sways together to the song: every beat swings it the other way, like a
/// crowd at a slow dance, and it settles back to straight once the music stops.
#[derive(Default)]
struct Dance {
    /// The loudness over the last second or so, to hear a beat stand out against.
    slow: f32,
    /// The loudness just before, to catch it rising (a beat's onset, not a held note).
    prev: f32,
    /// Seconds since the last beat.
    since: f32,
    /// Which way the next beat swings: +1 right, -1 left; 0 at rest.
    target: f32,
    side: f32,
    /// Where the swing is (-1..1) and how fast it's going.
    swing: f32,
    vel: f32,
}

impl Dance {
    /// `level` is the song's raw loudness, 0 when paused.
    fn step(&mut self, dt: f32, level: f32) {
        self.since += dt;
        let rising = level - self.prev;
        self.prev = level;
        let beat = level > 0.02 && level > self.slow * 1.18 && rising > 0.0 && self.since > 0.32;
        self.slow += (level - self.slow) * (1.0 - (-dt * 1.2).exp());
        if beat {
            self.since = 0.0;
            self.side = if self.side > 0.0 { -1.0 } else { 1.0 };
            // A harder hit swings further.
            self.target = self.side * (0.55 + ((level / self.slow.max(0.01)) - 1.0).clamp(0.0, 0.45));
        }
        // No beat for a while (a quiet bridge, paused): ease back to standing straight.
        if self.since > 1.6 {
            self.target *= (-dt * 1.5).exp();
        }
        // A soft spring toward the target: a sway, not a snap.
        let (k, damp) = (38.0, 7.5);
        self.vel += ((self.target - self.swing) * k - self.vel * damp) * dt;
        self.swing += self.vel * dt;
    }
}

struct Snow {
    flakes: Vec<Flake>,
    rect: Rect,
    last: f64,
    seed: u32,
    wind: f32,
    pointer: Option<Pos2>,
    /// Smoothed loudness, so the snow eases into and out of the chorus.
    energy: f32,
    /// The whole snowfall swaying to the beat.
    dance: Dance,
    /// The drift's depth in each column, and where it lies: the bar's top edge, from
    /// left to right, at y. None while there's no bar (Now playing, full screen): the
    /// drift waits, unseen, for it to come back.
    pile: [f32; PILE_BINS],
    ledge: Option<(f32, f32, f32)>,
}

static SNOW: Mutex<Option<Snow>> = Mutex::new(None);

/// The Snow setting: whether it falls in its season, and a color picked for it (none:
/// white on dark pages, slate on light ones).
#[derive(Clone, Copy)]
struct Conf {
    on: bool,
    color: Option<Color32>,
    /// Whether it drifts on the player bar.
    drift: bool,
}

static CONF: Mutex<Option<Conf>> = Mutex::new(None);

fn conf_file() -> std::path::PathBuf {
    crate::data_dir().join("snow")
}

/// The file is three lines: `on` or `off`, a color as `#rrggbb` or nothing, then
/// `drift` or `nodrift`.
fn conf() -> Conf {
    let Ok(mut c) = CONF.lock() else { return Conf { on: true, color: None, drift: true } };
    *c.get_or_insert_with(|| {
        let text = std::fs::read_to_string(conf_file()).unwrap_or_default();
        let mut lines = text.lines();
        let on = lines.next().map(str::trim) != Some("off");
        let color = lines.next().and_then(|l| {
            let h = l.trim().strip_prefix('#')?;
            let v = u32::from_str_radix(h, 16).ok().filter(|_| h.len() == 6)?;
            Some(Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8))
        });
        let drift = lines.next().map(str::trim) != Some("nodrift");
        Conf { on, color, drift }
    })
}

fn save(conf: Conf) {
    if let Ok(mut c) = CONF.lock() {
        *c = Some(conf);
    }
    let color = conf.color.map_or(String::new(), |c| format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b()));
    let drift = if conf.drift { "drift" } else { "nodrift" };
    if let Err(e) = std::fs::write(conf_file(), format!("{}\n{color}\n{drift}\n", if conf.on { "on" } else { "off" })) {
        log::warn!("snow: couldn't save the setting: {e}");
    }
}

/// Whether snow falls in its season (the Snow toggle).
pub fn enabled() -> bool {
    conf().on
}

pub fn set_enabled(on: bool) {
    save(Conf { on, ..conf() });
}

/// Whether snow drifts on the player bar (the Snow drifts toggle).
pub fn drifts() -> bool {
    conf().drift
}

pub fn set_drifts(drift: bool) {
    save(Conf { drift, ..conf() });
}

/// The color picked for the snow, if any.
pub fn color() -> Option<Color32> {
    conf().color
}

/// Pick a color for the snow, or `None` for the one that suits the page.
pub fn set_color(color: Option<Color32>) {
    save(Conf { color, ..conf() });
}

/// What a flake is drawn in when no color is picked.
pub fn auto_color(light: bool) -> Color32 {
    if light { Color32::from_rgb(96, 118, 150) } else { Color32::from_rgb(232, 242, 255) }
}

impl Snow {
    fn rand(&mut self) -> f32 {
        // xorshift32: plenty for snow.
        let mut x = self.seed;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.seed = x;
        (x >> 8) as f32 / (1u32 << 24) as f32
    }

    fn flake(&mut self, rect: Rect, anywhere: bool) -> Flake {
        let z = 0.3 + 0.7 * self.rand().powf(1.7);
        let x = rect.left() + self.rand() * rect.width();
        let y = if anywhere { rect.top() + self.rand() * rect.height() } else { rect.top() - 10.0 - self.rand() * 40.0 };
        let (rot, spin) = (self.rand() * std::f32::consts::TAU, (self.rand() - 0.5) * 0.8);
        Flake { pos: pos2(x, y), z, rot, spin, phase: self.rand() * std::f32::consts::TAU, sway: 5.0 + self.rand() * 14.0, kick: Vec2::ZERO, loose: false }
    }

    fn fit(&mut self, rect: Rect) {
        if self.rect == rect && !self.flakes.is_empty() {
            return;
        }
        let want = ((rect.area() / AREA_PER_FLAKE) as usize).clamp(40, MAX_FLAKES);
        // Keep flakes where they were, scaled to the new size: resizing shouldn't reset the snow.
        if self.rect.width() > 1.0 && self.rect.height() > 1.0 {
            let (old, sx, sy) = (self.rect, rect.width() / self.rect.width(), rect.height() / self.rect.height());
            for f in &mut self.flakes {
                f.pos = rect.min + vec2((f.pos.x - old.left()) * sx, (f.pos.y - old.top()) * sy);
            }
        }
        self.flakes.truncate(want);
        while self.flakes.len() < want {
            let f = self.flake(rect, true);
            self.flakes.push(f);
        }
        self.rect = rect;
    }

    fn step(&mut self, dt: f32, now: f32, pointer: Option<Pos2>, level: f32) {
        let rect = self.rect;
        self.dance.step(dt, level / 3.0);
        self.energy += (level - self.energy) * (1.0 - (-dt * 4.0).exp());
        let e = self.energy.clamp(0.0, 1.0);

        // Sideways mouse movement stirs a gust.
        if let (Some(p), Some(q)) = (pointer, self.pointer) {
            self.wind += ((p.x - q.x) * 0.9).clamp(-60.0, 60.0);
        }
        self.pointer = pointer;
        self.wind *= (-dt * 1.4).exp();
        self.wind = self.wind.clamp(-220.0, 220.0);

        let fall = 1.0 + e * 2.2;
        let swirl = 1.0 + e * 1.5;
        for i in 0..self.flakes.len() {
            let mut f = self.flakes[i];
            let speed = (16.0 + 50.0 * f.z) * fall;
            let sway = (now * (0.6 + 0.5 * f.z) + f.phase).sin() * f.sway * swirl;
            let mut v = vec2(sway + self.wind * f.z, speed);
            if let Some(p) = pointer {
                let d = f.pos - p;
                let r = PUSH_RADIUS * (0.5 + 0.5 * f.z);
                let len = d.length();
                if len < r && len > 0.01 {
                    f.kick += d / len * (1.0 - len / r) * 900.0 * f.z * dt;
                }
            }
            f.kick *= (-dt * 2.5).exp();
            v += f.kick;
            let was_y = f.pos.y;
            f.pos += v * dt;
            f.rot += f.spin * dt * (1.0 + e);

            // On the drift: near flakes stay; far ones fall on, behind the bar.
            if let Some((l, r, y)) = self.ledge
                && f.pos.x >= l
                && f.pos.x < r
                && (f.z > 0.5 || f.loose)
                && f.pos.y >= y - self.pile[bin(l, r, f.pos.x)]
                // Crossing it, not already below (as flakes scattered at the start are).
                && was_y < y - self.pile[bin(l, r, f.pos.x)] + 2.0
            {
                settle(&mut self.pile, bin(l, r, f.pos.x), 0.9 * f.z);
                if f.loose {
                    f.pos.y = f32::INFINITY;
                } else {
                    f = self.flake(rect, false);
                }
            }
            // Off the bottom: back in at the top (thrown ones are done). Off a side: wrap.
            if f.pos.y > rect.bottom() + 12.0 && !f.loose {
                f = self.flake(rect, false);
            }
            if f.pos.x < rect.left() - 20.0 {
                f.pos.x += rect.width() + 40.0;
            } else if f.pos.x > rect.right() + 20.0 {
                f.pos.x -= rect.width() + 40.0;
            }
            self.flakes[i] = f;
        }
        self.flakes.retain(|f| !(f.loose && f.pos.y > rect.bottom() + 12.0));
        if let Some((l, r, y)) = self.ledge {
            self.brush(pointer, l, r, y, dt);
        }
        slump(&mut self.pile, dt);
    }

    /// Throw the drift up where the pointer brushes it.
    fn brush(&mut self, pointer: Option<Pos2>, l: f32, r: f32, y: f32, dt: f32) {
        let Some(p) = pointer else { return };
        if p.x < l - BRUSH_RADIUS || p.x > r + BRUSH_RADIUS || p.y < y - PILE_MAX - 14.0 || p.y > y + 6.0 {
            return;
        }
        let w = (r - l) / PILE_BINS as f32;
        for i in 0..PILE_BINS {
            let x = l + (i as f32 + 0.5) * w;
            let near = 1.0 - (x - p.x).abs() / BRUSH_RADIUS;
            if near <= 0.0 || self.pile[i] < 0.05 {
                continue;
            }
            let off = (self.pile[i] * (1.0 - (-dt * 10.0 * near).exp())).max(0.05).min(self.pile[i]);
            self.pile[i] -= off;
            // About a flake for every point of depth thrown.
            if self.flakes.iter().filter(|f| f.loose).count() < MAX_LOOSE && self.rand() < off * 1.2 {
                let mut f = self.flake(self.rect, true);
                f.pos = pos2(x, y - self.pile[i] - 2.0);
                f.z = 0.6 + 0.4 * self.rand();
                f.kick = vec2((x - p.x).signum() * (40.0 + 90.0 * self.rand()), -(160.0 + 160.0 * self.rand()));
                f.loose = true;
                self.flakes.push(f);
            }
        }
    }

    fn draw(&self, painter: &Painter, light: bool) {
        let rect = self.rect;
        let center = rect.center();
        // Parallax: near flakes follow the pointer a little, far ones the other way.
        let look = self.pointer.map_or(Vec2::ZERO, |p| (p - center) / rect.size().max(vec2(1.0, 1.0)));
        // Steady: no flashing with the music, only the sway.
        let bright = 0.9;
        // Ice on dark art; on a white wash it would vanish, so a cool slate there.
        let picked = color();
        let c = picked.unwrap_or_else(|| auto_color(light));
        let (rgb, max_a) = ([c.r(), c.g(), c.b()], if light && picked.is_none() { 210.0 } else { 255.0 });
        let color = |a: f32| Color32::from_rgba_unmultiplied(rgb[0], rgb[1], rgb[2], (a.clamp(0.0, 1.0) * max_a) as u8);
        // Far first, so near crystals cross in front of the powder.
        let mut order: Vec<&Flake> = self.flakes.iter().collect();
        order.sort_by(|a, b| a.z.total_cmp(&b.z));
        let mut shapes = Vec::with_capacity(order.len() * 8);
        for f in order {
            // Near flakes sway wider, so the swing has depth.
            let p = f.pos + look * (f.z - 0.55) * 40.0 + vec2(self.dance.swing * (6.0 + 26.0 * f.z), 0.0);
            if !rect.expand(16.0).contains(p) {
                continue;
            }
            let a = (0.35 + 0.55 * f.z) * bright;
            if f.z < CRYSTAL_Z {
                shapes.push(egui::Shape::circle_filled(p, 0.7 + 1.2 * f.z, color(a * 0.8)));
                continue;
            }
            let size = 3.0 + 9.0 * f.z;
            crystal(&mut shapes, p, size, f.rot + self.dance.swing * 0.35, egui::Stroke::new((size * 0.12).max(0.8), color(a)));
        }
        painter.extend(shapes);
        if let Some((l, r, y)) = self.ledge {
            self.draw_pile(painter, light, l, r, y);
        }
    }

    /// The drift along the bar: a soft white body, bluer at its foot, with a bright crest.
    fn draw_pile(&self, painter: &Painter, light: bool, l: f32, r: f32, y: f32) {
        if self.pile.iter().all(|h| *h < 0.3) {
            return;
        }
        let picked = color();
        let mix = |a: Color32, b: Color32, t: f32| Color32::from_rgb((a.r() as f32 + (b.r() as f32 - a.r() as f32) * t) as u8, (a.g() as f32 + (b.g() as f32 - a.g() as f32) * t) as u8, (a.b() as f32 + (b.b() as f32 - a.b() as f32) * t) as u8);
        let white = Color32::from_rgb(250, 252, 255);
        let (top, foot) = match picked {
            Some(c) => (mix(c, white, 0.55), mix(c, white, 0.2)),
            None if light => (white, Color32::from_rgb(222, 230, 242)),
            None => (Color32::from_rgb(244, 248, 255), Color32::from_rgb(196, 210, 232)),
        };
        let w = (r - l) / PILE_BINS as f32;
        // Depth at each column's edges, smoothed, so the crest is a curve, not steps.
        let edge = |i: usize| {
            let a = self.pile[i.saturating_sub(1).min(PILE_BINS - 1)];
            let b = self.pile[i.min(PILE_BINS - 1)];
            (a + b) / 2.0
        };
        let mut mesh = egui::Mesh::default();
        let mut crest = Vec::with_capacity(PILE_BINS + 1);
        for i in 0..=PILE_BINS {
            let x = l + i as f32 * w;
            let h = edge(i);
            let at = mesh.vertices.len() as u32;
            mesh.colored_vertex(pos2(x, y - h), top);
            mesh.colored_vertex(pos2(x, y + 1.0), foot);
            if i > 0 {
                mesh.add_triangle(at - 2, at - 1, at);
                mesh.add_triangle(at - 1, at + 1, at);
            }
            crest.push(pos2(x, y - h));
        }
        painter.add(egui::Shape::mesh(mesh));
        // On light pages a white drift needs an edge to be seen at all.
        let line = if light { Color32::from_rgba_unmultiplied(110, 130, 160, 110) } else { Color32::from_white_alpha(200) };
        painter.add(egui::Shape::line(crest, egui::Stroke::new(1.0, line)));
    }
}

/// The drift's column under `x`, on a bar from `l` to `r`.
fn bin(l: f32, r: f32, x: f32) -> usize {
    (((x - l) / (r - l)) * PILE_BINS as f32).clamp(0.0, PILE_BINS as f32 - 1.0) as usize
}

/// A flake lands in column `i`: most of it there, the rest on either side.
fn settle(pile: &mut [f32; PILE_BINS], i: usize, amount: f32) {
    for (d, share) in [(-2i32, 0.12), (-1, 0.24), (0, 0.4), (1, 0.24), (2, 0.12)] {
        if let Some(h) = usize::try_from(i as i32 + d).ok().and_then(|j| pile.get_mut(j)) {
            *h = (*h + amount * share).min(PILE_MAX);
        }
    }
}

/// Where the drift is steeper than snow stands, some slides to the lower side.
fn slump(pile: &mut [f32; PILE_BINS], dt: f32) {
    let k = (dt * 3.0).min(0.5);
    for i in 0..PILE_BINS - 1 {
        let d = pile[i] - pile[i + 1];
        if d.abs() > 1.2 {
            let m = (d.abs() - 1.2) * 0.5 * k * d.signum();
            pile[i] -= m;
            pile[i + 1] += m;
        }
    }
}

/// A six-armed snow crystal: each arm a spine with two pairs of barbs.
fn crystal(out: &mut Vec<egui::Shape>, c: Pos2, s: f32, rot: f32, stroke: egui::Stroke) {
    let at = |ang: f32, along: f32, side: f32| {
        let (sin, cos) = ang.sin_cos();
        // Up the arm is `along`, across it is `side`.
        c + vec2(sin * along + cos * side, -cos * along + sin * side)
    };
    for i in 0..6 {
        let ang = rot + i as f32 * std::f32::consts::FRAC_PI_3;
        out.push(egui::Shape::line_segment([c, at(ang, s, 0.0)], stroke));
        for (base, tip, w) in [(0.55, 0.8, 0.28), (0.3, 0.42, 0.16)] {
            out.push(egui::Shape::line_segment([at(ang, s * base, 0.0), at(ang, s * tip, s * w)], stroke));
            out.push(egui::Shape::line_segment([at(ang, s * base, 0.0), at(ang, s * tip, -s * w)], stroke));
        }
    }
}

/// Whether it's snow season, or `YTM_SEASON` says so.
pub fn on() -> bool {
    match std::env::var("YTM_SEASON").as_deref() {
        Ok("off") => return false,
        Ok("snow") => return true,
        _ => {}
    }
    if !enabled() {
        return false;
    }
    let (m, d) = today();
    m == 12 || (m == 1 && d <= 15)
}

/// Today's month and day, at UTC+7 (close enough for a season anywhere).
fn today() -> (u32, u32) {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs()) + 7 * 3600;
    // Howard Hinnant's civil_from_days.
    let z = (secs / 86_400) as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (m, d)
}

/// Draw the snow over `rect`. `level` is the song's loudness (0 when paused).
/// `ledge` is the bar's top edge to drift against (left, right, y), when there is one.
pub fn paint(ctx: &egui::Context, painter: &Painter, rect: Rect, now: f64, level: f32, light: bool, ledge: Option<(f32, f32, f32)>) {
    if !on() || rect.width() < 2.0 || rect.height() < 2.0 {
        return;
    }
    let Ok(mut guard) = SNOW.lock() else { return };
    let snow = guard.get_or_insert_with(|| Snow {
        flakes: Vec::new(),
        rect: Rect::NOTHING,
        last: now,
        seed: 0x9E37_79B9 ^ (now.to_bits() as u32 | 1),
        wind: 0.0,
        pointer: None,
        energy: 0.0,
        dance: Dance::default(),
        pile: [0.0; PILE_BINS],
        ledge: None,
    });
    snow.fit(rect);
    snow.ledge = ledge;
    if !drifts() {
        snow.ledge = None;
        snow.pile = [0.0; PILE_BINS];
    }
    let still = crate::theme::anim_off();
    if !still {
        // Long gaps (window hidden, both screens drawing in one frame) don't jump the snow.
        let dt = (now - snow.last).clamp(0.0, 0.05) as f32;
        if dt > 0.0 {
            let pointer = ctx.input(|i| i.pointer.hover_pos()).filter(|p| rect.contains(*p));
            snow.step(dt, now as f32, pointer, level * 3.0);
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(33));
    }
    snow.last = now;
    snow.draw(painter, light);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flakes_stay_in_the_window() {
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0));
        let mut s = Snow { flakes: Vec::new(), rect: Rect::NOTHING, last: 0.0, seed: 7, wind: 0.0, pointer: None, energy: 0.0, dance: Dance::default(), pile: [0.0; PILE_BINS], ledge: None };
        s.fit(rect);
        assert_eq!(s.flakes.len(), 87);
        for k in 0..2000 {
            s.step(1.0 / 30.0, k as f32 / 30.0, Some(pos2(400.0, 300.0 + (k % 50) as f32 * 4.0)), 0.8);
        }
        assert!(s.flakes.iter().all(|f| f.pos.y <= rect.bottom() + 12.0 + 1.0 && f.pos.x.abs() < 2000.0));
    }

    #[test]
    fn snow_drifts_on_the_bar_and_brushes_off() {
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0));
        let mut s = Snow { flakes: Vec::new(), rect: Rect::NOTHING, last: 0.0, seed: 5, wind: 0.0, pointer: None, energy: 0.0, dance: Dance::default(), pile: [0.0; PILE_BINS], ledge: None };
        s.fit(rect);
        s.ledge = Some((0.0, 800.0, 520.0));
        for k in 0..30 * 300 {
            s.step(1.0 / 30.0, k as f32 / 30.0, None, 0.0);
        }
        let depth = s.pile.iter().sum::<f32>() / PILE_BINS as f32;
        assert!(depth > 0.5 && s.pile.iter().all(|h| *h <= PILE_MAX), "{depth}");
        // Brushing the middle clears it there and throws flakes up.
        let mid = bin(0.0, 800.0, 400.0);
        for k in 0..30 {
            s.step(1.0 / 30.0, k as f32 / 30.0, Some(pos2(400.0, 515.0)), 0.0);
        }
        assert!(s.pile[mid] < 0.3, "{}", s.pile[mid]);
        assert!(s.flakes.iter().any(|f| f.loose));
    }

    #[test]
    fn the_snow_sways_to_the_beat_and_rests_when_it_stops() {
        let mut d = Dance::default();
        let mut sides = Vec::new();
        // Two seconds of a beat every half second, quiet between.
        for i in 0..240 {
            let t = i as f32 / 120.0;
            let level = if (t % 0.5) < 0.05 { 0.6 } else { 0.15 };
            d.step(1.0 / 120.0, level);
            if d.since == 0.0 {
                sides.push(d.side);
            }
        }
        assert!(sides.len() >= 3, "{sides:?}");
        assert!(sides.windows(2).all(|w| w[0] != w[1]), "it swings back and forth: {sides:?}");
        // Paused: back to straight.
        for _ in 0..600 {
            d.step(1.0 / 120.0, 0.0);
        }
        assert!(d.swing.abs() < 0.05, "{}", d.swing);
    }

    #[test]
    fn resizing_keeps_the_snow() {
        let mut s = Snow { flakes: Vec::new(), rect: Rect::NOTHING, last: 0.0, seed: 3, wind: 0.0, pointer: None, energy: 0.0, dance: Dance::default(), pile: [0.0; PILE_BINS], ledge: None };
        s.fit(Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 800.0)));
        let x = s.flakes[0].pos.x;
        s.fit(Rect::from_min_size(Pos2::ZERO, vec2(500.0, 800.0)));
        assert!((s.flakes[0].pos.x - x * 0.5).abs() < 0.01);
    }
}
