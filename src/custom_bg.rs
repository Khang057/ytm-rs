//! Your own picture or video behind the pages, in place of the album art (Settings ›
//! Appearance › Background image).
//!
//! The picked file is copied to `<data dir>/background` (the format is read from the
//! bytes), so it stays when the original is moved or deleted. It's decoded on a thread
//! of its own, shrunk to at most `MAX_SIDE` and blurred as the Background blur setting says
//! and a huge photo costs no more than a screen's worth of texture. Drawn to cover the
//! window by `shell::background`, showing the part picked in Settings (the Frame: a
//! centre and a zoom, kept in `<data dir>/background-frame`); the seasonal snow falls
//! over it.
//!
//! A video (MP4 or MOV with H.264, the usual kind) loops on its own, decoded on the CPU
//! by video.rs at no more than `VIDEO_SIDE` wide: soft enough to sit behind text, and a
//! fraction of the work of full size. It's checked before it's kept, so one that can't
//! play leaves the background as it was.

use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};

use egui::{Color32, ColorImage, Painter, Rect, TextureHandle, TextureOptions, Vec2, pos2, vec2};

/// Longest side kept, in pixels: past a 1440p screen, more is only memory.
const MAX_SIDE: u32 = 2560;
/// How soft a picture is drawn, 0 (sharp) ..= `MAX_BLUR`, in the Blur setting's steps:
/// each is a pixel of Gaussian sigma on the shrunk picture; Off by default, as sharp as the picture is. Kept in `<data dir>/background-blur`.
pub const MAX_BLUR: u32 = 10;
pub const DEFAULT_BLUR: u32 = 0;
static BLUR_LEVEL: AtomicU32 = AtomicU32::new(u32::MAX);

/// The part of the picture shown: its centre (0..1 across and down) and how far it's
/// zoomed in past just covering the window (1 ..= `MAX_ZOOM`).
#[derive(Clone, Copy, PartialEq)]
pub struct Frame {
    pub cx: f32,
    pub cy: f32,
    pub zoom: f32,
}

impl Default for Frame {
    fn default() -> Self {
        Self { cx: 0.5, cy: 0.5, zoom: 1.0 }
    }
}

pub const MAX_ZOOM: f32 = 4.0;
static FRAME: Mutex<Option<Frame>> = Mutex::new(None);

fn frame_file() -> PathBuf {
    crate::data_dir().join("background-frame")
}

/// The Frame setting.
pub fn frame() -> Frame {
    let Ok(mut f) = FRAME.lock() else { return Frame::default() };
    *f.get_or_insert_with(|| {
        let text = std::fs::read_to_string(frame_file()).unwrap_or_default();
        let v: Vec<f32> = text.split_whitespace().filter_map(|t| t.parse().ok()).collect();
        match v[..] {
            [cx, cy, zoom] => Frame { cx: cx.clamp(0.0, 1.0), cy: cy.clamp(0.0, 1.0), zoom: zoom.clamp(1.0, MAX_ZOOM) },
            _ => Frame::default(),
        }
    })
}

/// Change the Frame; `save` writes it down too (not on every step of a drag).
pub fn set_frame(f: Frame, save: bool) {
    let f = Frame { cx: f.cx.clamp(0.0, 1.0), cy: f.cy.clamp(0.0, 1.0), zoom: f.zoom.clamp(1.0, MAX_ZOOM) };
    if let Ok(mut s) = FRAME.lock() {
        *s = Some(f);
    }
    if save && let Err(e) = std::fs::write(frame_file(), format!("{} {} {}", f.cx, f.cy, f.zoom)) {
        log::warn!("background image: couldn't save the frame: {e}");
    }
}

/// The part of a `size` picture that covers a `screen`-sized window, as texture
/// coordinates, for `frame`: the zoom shrinks it, and its centre stays far enough in
/// that it never runs off the picture.
pub fn view(size: Vec2, screen: Vec2, frame: Frame) -> Rect {
    let aspect = screen.x / screen.y.max(1.0);
    let (u0, v0) = if size.x / size.y.max(1.0) > aspect { (aspect * size.y / size.x, 1.0) } else { (1.0, size.x / (aspect * size.y)) };
    let (u, v) = (u0 / frame.zoom, v0 / frame.zoom);
    let cx = frame.cx.clamp(u / 2.0, 1.0 - u / 2.0);
    let cy = frame.cy.clamp(v / 2.0, 1.0 - v / 2.0);
    Rect::from_center_size(pos2(cx, cy), vec2(u, v))
}

/// The picture (or the video's last frame) and its size, for the Frame preview.
pub fn texture() -> Option<(egui::TextureId, Vec2)> {
    let s = STATE.lock().ok()?;
    match &*s {
        State::Shown(t) | State::Video(_, Some(t)) => Some((t.id(), t.size_vec2())),
        _ => None,
    }
}
/// Widest a video's frames are made (they're shrunk by whole steps, so up to this).
const VIDEO_SIDE: u32 = 1920;
/// Bigger files than this aren't read: a background loop is seconds, not a film.
const MAX_FILE: u64 = 300 << 20;

enum State {
    /// Not looked for yet: the first frame reads the saved file, if there is one.
    Unknown,
    /// No picture.
    None,
    /// Being decoded on its thread.
    Loading,
    /// Decoded, waiting for the UI thread to make it a texture.
    Ready(ColorImage),
    Shown(TextureHandle),
    /// A looping video, and the texture its frames go to once the first is in.
    Video(crate::video::Loop, Option<TextureHandle>),
}

/// MP4 and MOV start with an `ftyp` box.
fn is_video(bytes: &[u8]) -> bool {
    bytes.get(4..8) == Some(b"ftyp")
}

static STATE: Mutex<State> = Mutex::new(State::Unknown);

fn file() -> PathBuf {
    crate::data_dir().join("background")
}

fn blur_file() -> PathBuf {
    crate::data_dir().join("background-blur")
}

/// The Blur setting, 0 ..= `MAX_BLUR`.
pub fn blur() -> u32 {
    let v = BLUR_LEVEL.load(Ordering::Relaxed);
    if v != u32::MAX {
        return v;
    }
    let v = std::fs::read_to_string(blur_file()).ok().and_then(|s| s.trim().parse().ok()).unwrap_or(DEFAULT_BLUR).min(MAX_BLUR);
    BLUR_LEVEL.store(v, Ordering::Relaxed);
    v
}

/// Change the Blur setting, and draw the picture again with it (the old one stays up
/// until the new one is ready).
pub fn set_blur(ctx: &egui::Context, level: u32) {
    let level = level.min(MAX_BLUR);
    BLUR_LEVEL.store(level, Ordering::Relaxed);
    if let Err(e) = std::fs::write(blur_file(), level.to_string()) {
        log::warn!("background image: couldn't save the blur: {e}");
    }
    if let Ok(bytes) = std::fs::read(file())
        && !is_video(&bytes)
    {
        decode_in_background(ctx, bytes, false);
    }
}

fn decode(bytes: &[u8]) -> anyhow::Result<ColorImage> {
    let img = image::load_from_memory(bytes)?;
    let img = if img.width().max(img.height()) > MAX_SIDE { img.resize(MAX_SIDE, MAX_SIDE, image::imageops::FilterType::Triangle) } else { img };
    let rgba = img.to_rgba8();
    let rgba = match blur() {
        0 => rgba,
        n => image::imageops::fast_blur(&rgba, n as f32),
    };
    let size = [rgba.width() as usize, rgba.height() as usize];
    Ok(ColorImage::from_rgba_unmultiplied(size, rgba.as_raw()))
}

/// Decode `bytes` on a thread, then show them. `save` also keeps them as the background.
fn load(ctx: &egui::Context, bytes: Vec<u8>, save: bool) {
    if let Ok(mut s) = STATE.lock() {
        *s = State::Loading;
    }
    decode_in_background(ctx, bytes, save);
}

/// `load` without clearing what's shown first: for a new blur, the picture stays meanwhile.
fn decode_in_background(ctx: &egui::Context, bytes: Vec<u8>, save: bool) {
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let keep = |bytes: &[u8]| {
            if save {
                if let Err(e) = std::fs::write(file(), bytes) {
                    log::warn!("background image: couldn't save it: {e}");
                }
                // A new picture starts whole, centred.
                set_frame(Frame::default(), true);
            }
        };
        let next = if is_video(&bytes) {
            match crate::video::probe_file(&bytes) {
                Ok(()) => {
                    keep(&bytes);
                    State::Video(crate::video::Loop::from_file(std::sync::Arc::new(bytes), VIDEO_SIDE), None)
                }
                Err(e) => {
                    log::warn!("background video: {e:#}");
                    State::None
                }
            }
        } else {
            match decode(&bytes) {
            Ok(img) => {
                keep(&bytes);
                State::Ready(img)
            }
            Err(e) => {
                log::warn!("background image: {e}");
                State::None
            }
            }
        };
        if let Ok(mut s) = STATE.lock() {
            *s = next;
        }
        ctx.request_repaint();
    });
}

/// Open the system's file picker; the picture chosen becomes the background.
pub fn pick(ctx: &egui::Context) {
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let Some(path) = rfd::FileDialog::new()
            .set_title(crate::tr!("settings-background-image"))
            .add_filter("Images and videos", &["jpg", "jpeg", "png", "webp", "mp4", "m4v", "mov"])
            .pick_file()
        else {
            return;
        };
        if std::fs::metadata(&path).is_ok_and(|m| m.len() > MAX_FILE) {
            log::warn!("background image: {} is too big", path.display());
            return;
        }
        match std::fs::read(&path) {
            Ok(bytes) => load(&ctx, bytes, true),
            Err(e) => log::warn!("background image: {e}"),
        }
    });
}

/// Back to the album art.
pub fn clear() {
    let _ = std::fs::remove_file(file());
    if let Ok(mut s) = STATE.lock() {
        *s = State::None;
    }
}

/// Whether there's a picture (or one on its way).
pub fn set() -> bool {
    STATE.lock().is_ok_and(|s| !matches!(*s, State::None | State::Unknown)) || file().exists()
}

/// Draw the picture over `rect`, darkened to `shade` (1 = as it is). False when there's
/// none (yet), for the album art to be drawn instead.
pub fn paint(ctx: &egui::Context, painter: &Painter, rect: Rect, shade: f32) -> bool {
    let Ok(mut s) = STATE.lock() else { return false };
    if matches!(*s, State::Unknown) {
        *s = State::None;
        if let Ok(bytes) = std::fs::read(file()) {
            drop(s);
            load(ctx, bytes, false);
            return false;
        }
        return false;
    }
    if let State::Ready(_) = &*s
        && let State::Ready(img) = std::mem::replace(&mut *s, State::Loading)
    {
        *s = State::Shown(ctx.load_texture("custom background", img, TextureOptions::LINEAR));
    }
    if let State::Video(clip, tex) = &mut *s {
        if clip.failed() {
            *s = State::None;
            return false;
        }
        let now = ctx.input(|i| i.time);
        if let Some(frame) = clip.take_due(now, !crate::theme::anim_off()) {
            match tex {
                Some(t) => t.set(frame.image, TextureOptions::LINEAR),
                None => *tex = Some(ctx.load_texture("custom background", frame.image, TextureOptions::LINEAR)),
            }
        }
        if !crate::theme::anim_off() {
            ctx.request_repaint_after(std::time::Duration::from_millis(16));
        }
    }
    let tex = match &*s {
        State::Shown(t) | State::Video(_, Some(t)) => t,
        _ => return false,
    };
    // Cover the window with the part of the picture the Frame picks.
    let uv = view(tex.size_vec2(), rect.size(), frame());
    let g = (shade.clamp(0.0, 1.0) * 255.0).round() as u8;
    painter.image(tex.id(), rect, uv, Color32::from_rgb(g, g, g));
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_view_covers_the_window_and_stays_on_the_picture() {
        // A square picture in a 16:9 window: all its width, a band of its height.
        let v = view(vec2(1000.0, 1000.0), vec2(1600.0, 900.0), Frame::default());
        assert!((v.width() - 1.0).abs() < 1e-4 && (v.height() - 0.5625).abs() < 1e-4 && (v.center().y - 0.5).abs() < 1e-4);
        // Pushed past the bottom, it stops at it.
        let v = view(vec2(1000.0, 1000.0), vec2(1600.0, 900.0), Frame { cx: 0.5, cy: 1.0, zoom: 1.0 });
        assert!((v.max.y - 1.0).abs() < 1e-4);
        // Zoomed in twice, half as much, still inside.
        let v = view(vec2(1920.0, 1080.0), vec2(1920.0, 1080.0), Frame { cx: 0.0, cy: 0.0, zoom: 2.0 });
        assert!((v.width() - 0.5).abs() < 1e-4 && v.min.x.abs() < 1e-4 && v.min.y.abs() < 1e-4);
    }
}
