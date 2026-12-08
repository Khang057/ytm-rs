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
}

static SNOW: Mutex<Option<Snow>> = Mutex::new(None);

/// The Snow setting: whether it falls in its season, and a color picked for it (none:
/// white on dark pages, slate on light ones).
#[derive(Clone, Copy)]
struct Conf {
    on: bool,
    color: Option<Color32>,
}

static CONF: Mutex<Option<Conf>> = Mutex::new(None);

fn conf_file() -> std::path::PathBuf {
    crate::data_dir().join("snow")
}

/// The file is two lines: `on` or `off`, then a color as `#rrggbb` or nothing.
fn conf() -> Conf {
    let Ok(mut c) = CONF.lock() else { return Conf { on: true, color: None } };
    *c.get_or_insert_with(|| {
        let text = std::fs::read_to_string(conf_file()).unwrap_or_default();
        let mut lines = text.lines();
        let on = lines.next().map(str::trim) != Some("off");
        let color = lines.next().and_then(|l| {
            let h = l.trim().strip_prefix('#')?;
            let v = u32::from_str_radix(h, 16).ok().filter(|_| h.len() == 6)?;
            Some(Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8))
        });
        Conf { on, color }
    })
}

fn save(conf: Conf) {
    if let Ok(mut c) = CONF.lock() {
        *c = Some(conf);
    }
    let color = conf.color.map_or(String::new(), |c| format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b()));
    if let Err(e) = std::fs::write(conf_file(), format!("{}\n{color}\n", if conf.on { "on" } else { "off" })) {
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
        Flake { pos: pos2(x, y), z, rot, spin, phase: self.rand() * std::f32::consts::TAU, sway: 5.0 + self.rand() * 14.0, kick: Vec2::ZERO }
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
            f.pos += v * dt;
            f.rot += f.spin * dt * (1.0 + e);

            // Off the bottom: back in at the top. Off a side: wrap around.
            if f.pos.y > rect.bottom() + 12.0 {
                f = self.flake(rect, false);
            }
            if f.pos.x < rect.left() - 20.0 {
                f.pos.x += rect.width() + 40.0;
            } else if f.pos.x > rect.right() + 20.0 {
                f.pos.x -= rect.width() + 40.0;
            }
            self.flakes[i] = f;
        }
    }

    fn draw(&self, painter: &Painter, light: bool, now: f32) {
        let rect = self.rect;
        let center = rect.center();
        // Parallax: near flakes follow the pointer a little, far ones the other way.
        let look = self.pointer.map_or(Vec2::ZERO, |p| (p - center) / rect.size().max(vec2(1.0, 1.0)));
        let bright = 0.75 + self.energy.clamp(0.0, 1.0) * 0.4;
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
            let p = f.pos + look * (f.z - 0.55) * 40.0;
            if !rect.expand(16.0).contains(p) {
                continue;
            }
            let a = (0.35 + 0.55 * f.z) * bright;
            if f.z < CRYSTAL_Z {
                shapes.push(egui::Shape::circle_filled(p, 0.7 + 1.2 * f.z, color(a * 0.8)));
                continue;
            }
            let size = 3.0 + 9.0 * f.z;
            crystal(&mut shapes, p, size, f.rot, egui::Stroke::new((size * 0.12).max(0.8), color(a)));
            // Now and then a near crystal catches the light.
            // Not on light pages, where a pale halo reads as a grey blot.
            if !light && f.z > 0.8 && (now * 3.0 + f.phase * 5.0).sin() > 0.97 {
                for (k, r) in [(0.10, 1.9), (0.16, 1.3), (0.28, 0.8)] {
                    shapes.push(egui::Shape::circle_filled(p, size * r, color(k)));
                }
            }
        }
        painter.extend(shapes);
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
pub fn paint(ctx: &egui::Context, painter: &Painter, rect: Rect, now: f64, level: f32, light: bool) {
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
    });
    snow.fit(rect);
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
    snow.draw(painter, light, now as f32);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flakes_stay_in_the_window() {
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0));
        let mut s = Snow { flakes: Vec::new(), rect: Rect::NOTHING, last: 0.0, seed: 7, wind: 0.0, pointer: None, energy: 0.0 };
        s.fit(rect);
        assert_eq!(s.flakes.len(), 87);
        for k in 0..2000 {
            s.step(1.0 / 30.0, k as f32 / 30.0, Some(pos2(400.0, 300.0 + (k % 50) as f32 * 4.0)), 0.8);
        }
        assert!(s.flakes.iter().all(|f| f.pos.y <= rect.bottom() + 12.0 + 1.0 && f.pos.x.abs() < 2000.0));
    }

    #[test]
    fn resizing_keeps_the_snow() {
        let mut s = Snow { flakes: Vec::new(), rect: Rect::NOTHING, last: 0.0, seed: 3, wind: 0.0, pointer: None, energy: 0.0 };
        s.fit(Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 800.0)));
        let x = s.flakes[0].pos.x;
        s.fit(Rect::from_min_size(Pos2::ZERO, vec2(500.0, 800.0)));
        assert!((s.flakes[0].pos.x - x * 0.5).abs() < 0.01);
    }
}
