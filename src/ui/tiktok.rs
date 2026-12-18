//! The TikTok frame: Now playing in a 9:16 window, for screen recordings to post as short
//! videos. The window stands up to the screen's height, the cover over the lyrics, with
//! nothing of the app around them (laid out as in full screen, without the monitor going
//! full screen). Leaving it puts the window back where and how it was.

use egui::{Pos2, Rect, Vec2, ViewportCommand, pos2, vec2};
use std::sync::Mutex;

/// The window's height to width.
const RATIO: f32 = 16.0 / 9.0;
/// The smallest the window may get while in the frame (points).
const MIN: Vec2 = vec2(240.0, 400.0);

#[derive(Clone, Copy, PartialEq, Debug)]
enum Step {
    /// Coming down from maximized before taking the frame's size.
    Unmaximize,
    Resize,
}

struct State {
    on: bool,
    /// Where the window was (outer position and inner size, points) and whether maximized.
    was: Option<(Pos2, Vec2, bool)>,
    step: Option<(Step, f64)>,
}

static STATE: Mutex<State> = Mutex::new(State { on: false, was: None, step: None });

pub fn on() -> bool {
    STATE.lock().is_ok_and(|s| s.on)
}

/// Into the frame: remembers the window's place, then stands it up.
pub fn enter(ctx: &egui::Context, now: f64) {
    let Ok(mut s) = STATE.lock() else { return };
    if s.on {
        return;
    }
    let (outer, inner, maximized) = ctx.input(|i| (i.viewport().outer_rect, i.viewport().inner_rect, i.viewport().maximized == Some(true)));
    let size = inner.map_or_else(|| ctx.content_rect().size(), |r| r.size());
    s.was = Some((outer.map_or(Pos2::ZERO, |r| r.min), size, maximized));
    s.on = true;
    ctx.send_viewport_cmd(ViewportCommand::MinInnerSize(MIN));
    if maximized {
        ctx.send_viewport_cmd(ViewportCommand::Maximized(false));
        s.step = Some((Step::Unmaximize, now));
    } else {
        s.step = Some((Step::Resize, now));
    }
    ctx.request_repaint();
}

/// Out of the frame, back to the window as it was.
pub fn leave(ctx: &egui::Context) {
    let Ok(mut s) = STATE.lock() else { return };
    if !s.on {
        return;
    }
    s.on = false;
    s.step = None;
    ctx.send_viewport_cmd(ViewportCommand::MinInnerSize(Vec2::from(crate::MIN_SIZE)));
    match s.was.take() {
        Some((pos, size, maximized)) => {
            let size = size.max(Vec2::from(crate::MIN_SIZE));
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(size));
            ctx.send_viewport_cmd(ViewportCommand::OuterPosition(pos));
            if maximized {
                ctx.send_viewport_cmd(ViewportCommand::Maximized(true));
            }
        }
        None => ctx.send_viewport_cmd(ViewportCommand::InnerSize(Vec2::from(crate::DEFAULT_SIZE))),
    }
    ctx.request_repaint();
}

/// Once a frame: carry out the move into the frame.
pub fn tick(ctx: &egui::Context, now: f64) {
    let Ok(mut s) = STATE.lock() else { return };
    let Some((step, since)) = s.step else { return };
    ctx.request_repaint();
    match step {
        Step::Unmaximize => {
            let down = ctx.input(|i| i.viewport().maximized != Some(true));
            if down || now - since > 0.5 {
                s.step = Some((Step::Resize, now));
            }
        }
        Step::Resize => {
            let area = work_area(ctx);
            let place = frame_place(area);
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(place.size()));
            ctx.send_viewport_cmd(ViewportCommand::OuterPosition(place.min));
            s.step = None;
        }
    }
}

/// The screen the window is on less the taskbar, in points.
fn work_area(ctx: &egui::Context) -> Rect {
    let ppp = ctx.pixels_per_point();
    let monitor = ctx.input(|i| i.viewport().monitor_size).unwrap_or(vec2(1280.0, 800.0));
    crate::fullscreen::work_area().map_or(Rect::from_min_size(Pos2::ZERO, monitor), |r| Rect::from_min_max(r.min / ppp, r.max / ppp))
}

/// The frame in `area`: as tall as fits with a little room, 9:16, in the middle.
fn frame_place(area: Rect) -> Rect {
    let h = (area.height() - 16.0).min(area.width() * RATIO).max(MIN.y).floor();
    let w = (h / RATIO).round();
    let r = Rect::from_center_size(area.center(), vec2(w, h));
    Rect::from_min_size(pos2(r.min.x.round(), r.min.y.round()), r.size())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_frame_is_nine_by_sixteen_and_fits_the_screen() {
        let area = Rect::from_min_size(Pos2::ZERO, vec2(1536.0, 816.0));
        let r = frame_place(area);
        assert!(area.contains_rect(r), "{r:?}");
        assert!((r.height() / r.width() - RATIO).abs() < 0.01, "{r:?}");
        assert!(r.height() > 780.0, "{r:?}");
        assert!((r.center().x - area.center().x).abs() < 1.0);
    }
}
