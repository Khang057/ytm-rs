//! Your own picture or video behind the pages, in place of the album art (Settings ›
//! Appearance › Background image).
//!
//! The picked file is copied to `<data dir>/background` (the format is read from the
//! bytes), so it stays when the original is moved or deleted. It's decoded on a thread
//! of its own, shrunk to at most `MAX_SIDE` and blurred as the Background blur setting says
//! and a huge photo costs no more than a screen's worth of texture. Drawn to cover the
//! window, cropped at the centre, by `shell::background`; the seasonal snow falls over it.
//!
//! A video (MP4 or MOV with H.264, the usual kind) loops on its own, decoded on the CPU
//! by video.rs at no more than `VIDEO_SIDE` wide: soft enough to sit behind text, and a
//! fraction of the work of full size. It's checked before it's kept, so one that can't
//! play leaves the background as it was.

use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};

use egui::{Color32, ColorImage, Painter, Rect, TextureHandle, TextureOptions, pos2, vec2};

/// Longest side kept, in pixels: past a 1440p screen, more is only memory.
const MAX_SIDE: u32 = 2560;
/// How soft a picture is drawn, 0 (sharp) ..= `MAX_BLUR`, in the Blur setting's steps:
/// each is a pixel of Gaussian sigma on the shrunk picture. Kept in `<data dir>/background-blur`.
pub const MAX_BLUR: u32 = 10;
pub const DEFAULT_BLUR: u32 = 1;
static BLUR_LEVEL: AtomicU32 = AtomicU32::new(u32::MAX);
/// Widest a video's frames are made (they're shrunk by whole steps, so up to this).
const VIDEO_SIDE: u32 = 960;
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
            if save && let Err(e) = std::fs::write(file(), bytes) {
                log::warn!("background image: couldn't save it: {e}");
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
    // Cover: fill the window, cropping the picture's overflow evenly on both sides.
    let [w, h] = tex.size().map(|v| v as f32);
    let (scale_w, scale_h) = (rect.width() / w, rect.height() / h);
    let scale = scale_w.max(scale_h);
    let (u, v) = ((rect.width() / (w * scale)).min(1.0), (rect.height() / (h * scale)).min(1.0));
    let uv = Rect::from_min_size(pos2((1.0 - u) / 2.0, (1.0 - v) / 2.0), vec2(u, v));
    let g = (shade.clamp(0.0, 1.0) * 255.0).round() as u8;
    painter.image(tex.id(), rect, uv, Color32::from_rgb(g, g, g));
    true
}
