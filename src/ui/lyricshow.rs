//! Lyrics show: the song's lyrics acted out on a make-believe desktop, for screen
//! recordings (TikTok and the like).
//!
//! Opened from Now playing's header (or Ctrl+Shift+L), it covers the whole window, player
//! bar included, with the app's own moving background (the art, or your picture or
//! video, and the snow) and, over it, a desktop where each sung line plays out in its
//! own little scene, one after another:
//!
//! 0. A code editor types `print("…")`, and its terminal prints the line.
//! 1. A folder opens, and a folder named after each word pops up as it's sung.
//! 2. Notepad (TextEdit on the macOS look) types the line as it's sung.
//! 3. Each word arrives as a notification, then a dialog shows the whole line.
//!
//! Everything follows the lyrics' own timing (word timing where the lyrics have it,
//! the line's otherwise), on the listener's clock as the lyrics panel has it, so a scene
//! changes when the line does. The lyrics inside the windows are the app's own lyrics
//! view (karaoke.rs), so they light up and glow word by word just as in Now playing.
//!
//! `YTM_LYRICSHOW_DEMO=1` opens it at start with made-up lines on their own clock
//! (`=wide`, `=mac`, `=wide-mac` for the other frames), to try it without a song.
//!
//! The frame is the window ("Wide"), or a 9:16 portrait frame in its middle ("Tall"),
//! the shape TikTok wants: record just that part of the screen. The few controls fade
//! out when the pointer rests, so they're not in the recording; Esc closes.

use std::sync::Mutex;

use egui::{Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, pos2, vec2};

use super::App;
use crate::lyrics::{Line, Lyrics, Sync};
use crate::theme;

struct State {
    open: bool,
    /// The 9:16 frame rather than the whole window.
    tall: bool,
    /// macOS-looking windows rather than Windows ones.
    mac: bool,
    /// When the pointer last moved, for fading the controls.
    moved: f64,
    last_pointer: Option<Pos2>,
}

static STATE: Mutex<State> = Mutex::new(State { open: false, tall: true, mac: false, moved: 0.0, last_pointer: None });

/// Whether the show covers the window.
pub fn is_open() -> bool {
    STATE.lock().is_ok_and(|s| s.open)
}

/// The demo opens the show at start, in the frame `YTM_LYRICSHOW_DEMO` names (`wide`,
/// `mac`, `wide-mac`; else tall, Windows).
fn demo_open() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        if let Some(v) = std::env::var_os("YTM_LYRICSHOW_DEMO")
            && let Ok(mut s) = STATE.lock()
        {
            let v = v.to_string_lossy();
            s.open = true;
            s.tall = !v.contains("wide");
            s.mac = v.contains("mac");
        }
    });
}

pub fn toggle() {
    if let Ok(mut s) = STATE.lock() {
        s.open = !s.open;
        s.moved = f64::NEG_INFINITY;
    }
}

/// The line being sung (or the one coming, in a gap), its number among the sung lines,
/// and lyric time in ms.
/// [`Now`] with its own copy of the line.
struct Now2 {
    line: Option<Line>,
    nth: usize,
    t: i32,
    none: bool,
}

struct Now<'a> {
    line: Option<&'a Line>,
    nth: usize,
    t: i32,
    /// No timed lyrics at all.
    none: bool,
}

/// `YTM_LYRICSHOW_DEMO=1`: made-up lines on a clock of their own, to try the scenes out
/// (and check them) without a song playing.
fn demo_lines() -> Option<&'static [Line]> {
    demo_lyrics().map(|l| &l.lines[..])
}

/// The demo's lines as lyrics, for the lyrics view.
fn demo_lyrics() -> Option<&'static Lyrics> {
    static DEMO: std::sync::OnceLock<Option<Lyrics>> = std::sync::OnceLock::new();
    DEMO.get_or_init(|| {
        std::env::var_os("YTM_LYRICSHOW_DEMO")?;
        let texts = ["Đêm nay phố vắng tênh", "Gió mang tên em đi xa", "Anh vẫn ngồi đây đợi", "Một bài hát chưa kịp hát"];
        Some(
            texts
                .iter()
                .enumerate()
                .map(|(i, t)| {
                    let start = 1000 + i as i32 * 4000;
                    // Word timing, a word every 450 ms.
                    let mut parts = Vec::new();
                    let words: Vec<&str> = t.split(' ').collect();
                    for (k, w) in words.iter().enumerate() {
                        let text = if k + 1 < words.len() { format!("{w} ") } else { (*w).to_owned() };
                        parts.push(crate::lyrics::Part { start: start + k as i32 * 450, dur: 400, text, bg: false });
                    }
                    Line { start, dur: 3600, text: (*t).into(), parts, ..Default::default() }
                })
                .collect(),
        )
        .map(|lines| Lyrics { lines, sync: Sync::Word, provider: crate::lyrics::Provider::LrclibSynced, language: None, songwriters: Vec::new(), unison: None })
    })
    .as_ref()
}

/// A line's scene stays this long past its end, so a short breath before the next line
/// doesn't flash the waiting terminal; the next line's own start ends it sooner.
const HOLD_MS: i32 = 2500;

fn now_line(app: &App) -> Now<'_> {
    if let Some(lines) = demo_lines() {
        static CLOCK: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
        let t = (CLOCK.get_or_init(std::time::Instant::now).elapsed().as_millis() % 17_000) as i32;
        return match lines.iter().position(|l| l.start <= t && t < l.end()) {
            Some(n) => Now { line: Some(&lines[n]), nth: n, t, none: false },
            None => match lines.iter().rposition(|l| l.start <= t && t < l.end() + HOLD_MS) {
                Some(n) => Now { line: Some(&lines[n]), nth: n, t: t.min(lines[n].end()), none: false },
                None => Now { line: None, nth: 0, t, none: false },
            },
        };
    }
    let empty = Now { line: None, nth: 0, t: 0, none: true };
    let Some((id, set)) = app.lyrics.as_ref() else { return empty };
    let Some(lyrics) = app.lyric_prefs.choose(id, set).and_then(|p| set.get(p)) else { return empty };
    if lyrics.sync == Sync::None {
        return empty;
    }
    // As the lyrics panel has it: what's audible, on the listener's timing.
    let pos = app.audio.status.position_smooth().as_secs_f64() - app.audio.status.lyric_latency().as_secs_f64();
    let t = ((pos - app.lyric_prefs.offset(id, lyrics.provider, lyrics.sync == Sync::Word)) * 1000.0) as i32;
    let sung: Vec<&Line> = lyrics.lines.iter().filter(|l| !l.instrumental && !l.text.trim().is_empty()).collect();
    // The latest line started, while it or its hold lasts.
    match sung.iter().rposition(|l| l.start <= t && t < l.end() + HOLD_MS) {
        Some(n) => Now { line: Some(sung[n]), nth: n, t: t.min(sung[n].end()), none: false },
        None => Now { line: None, nth: sung.iter().position(|l| l.start > t).unwrap_or(sung.len()), t, none: false },
    }
}

/// When each word of `line` starts, in ms: from its timed parts, or spread over the
/// first 70% of the line.
fn word_starts(line: &Line) -> Vec<(String, i32)> {
    let words: Vec<&str> = line.text.split_whitespace().collect();
    if line.parts.iter().any(|p| p.dur > 0) {
        // Parts can be syllables: a word starts with the part its first letter is in.
        let mut out = Vec::new();
        let mut at = 0usize;
        let mut starts = Vec::new();
        for p in line.parts.iter().filter(|p| !p.bg) {
            starts.push((at, p.start));
            at += p.text.chars().count();
        }
        let mut c = 0usize;
        for w in &words {
            let pos = line.text.chars().skip(c).collect::<String>().find(w).map_or(c, |b| c + line.text.chars().skip(c).collect::<String>()[..b].chars().count());
            let start = starts.iter().rev().find(|(a, _)| *a <= pos).map_or(line.start, |s| s.1);
            out.push(((*w).to_owned(), start));
            c = pos + w.chars().count();
        }
        return out;
    }
    let n = words.len().max(1) as i32;
    words.iter().enumerate().map(|(i, w)| ((*w).to_owned(), line.start + line.dur * 7 / 10 * i as i32 / n)).collect()
}

/// `text` laid out to wrap at `width` (the app's `widgets::galley` keeps to one line).
fn wrapped(ui: &egui::Ui, text: &str, font: FontId, color: Color32, width: f32) -> std::sync::Arc<egui::Galley> {
    ui.painter().layout(text.to_owned(), font, color, width.max(10.0))
}

fn ease(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    1.0 - (1.0 - x).powi(3)
}

fn with_a(c: Color32, a: f32) -> Color32 {
    let a = a.clamp(0.0, 1.0);
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (c.a() as f32 * a) as u8)
}

/// The lyrics as the app's own lyrics view draws them (Now playing's: the line being
/// sung lit word by word with its glow, its neighbours dimmed), in `rect`, at `size`
/// points. `ink` replaces the theme's colours, for a light window.
fn lyrics_view(app: &mut App, ui: &mut egui::Ui, rect: Rect, size: f32, ink: Option<Color32>, now: f64) {
    let (lyrics, key, t) = if let Some(l) = demo_lyrics() {
        static CLOCK: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
        (l, 1u64, (CLOCK.get_or_init(std::time::Instant::now).elapsed().as_millis() % 17_000) as f64 / 1000.0)
    } else {
        let Some((id, set)) = app.lyrics.as_ref() else { return };
        let Some(lyrics) = app.lyric_prefs.choose(id, set).and_then(|p| set.get(p)) else { return };
        let pos = app.audio.status.position_smooth().as_secs_f64() - app.audio.status.lyric_latency().as_secs_f64();
        let t = pos - app.lyric_prefs.offset(id, lyrics.provider, lyrics.sync == Sync::Word);
        let key = {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            id.hash(&mut h);
            lyrics.provider.key().hash(&mut h);
            h.finish()
        };
        (lyrics, key, t)
    };
    // The layout depends on the size and the ink too.
    let key = key ^ (size.to_bits() as u64).rotate_left(17) ^ u64::from(ink.is_some()) << 40;
    let style = app.lyric_prefs.style(app.look());
    let accent = app.accent_color();
    let own = super::karaoke::Own { scale: 1.0, weight: None, deco_scale: 1.0, size: Some(size), anchor: Some(0.5), padding: None, ink, follow: false, active_row: false };
    let n = lyrics.lines.len();
    let frame = super::karaoke::Frame {
        lyrics,
        key,
        roman: (0..n).map(|_| None).collect(),
        trans: vec![None; n],
        t,
        playing: app.playing() || demo_lyrics().is_some(),
        now,
        rect,
        style,
        accent,
        centered: false,
        own,
        fullscreen: false,
        glass_chip: None,
        quick_scroll: false,
        soft: true,
        copy_menu: false,
    };
    let mut view = std::mem::take(&mut app.lyricshow_view);
    let mut vui = ui.new_child(egui::UiBuilder::new().max_rect(rect));
    vui.set_clip_rect(rect.intersect(ui.clip_rect()));
    let _ = view.show(&mut vui, frame);
    app.lyricshow_view = view;
}

/// A window: shadow, glassy body, title bar with the Windows or macOS buttons. Opens with
/// a small zoom and fade over `open` (0..1). Returns its body (below the title bar).
fn window(p: &egui::Painter, r: Rect, title: &str, mac: bool, light: bool, open: f32, s: f32) -> Rect {
    let o = ease(open * 3.0);
    let r = Rect::from_center_size(r.center(), r.size() * (0.92 + 0.08 * o));
    let rad = if mac { 10.0 * s } else { 6.0 * s };
    for i in 0..6 {
        let g = i as f32 * 3.0 * s;
        p.rect_filled(r.expand(g).translate(vec2(0.0, 6.0 * s)), rad + g, with_a(Color32::BLACK, 0.06 * o));
    }
    let body = if light { Color32::from_rgb(250, 250, 248) } else { Color32::from_rgba_unmultiplied(22, 22, 30, 215) };
    p.rect_filled(r, rad, with_a(body, o));
    p.rect_stroke(r, rad, Stroke::new(1.0, with_a(Color32::from_white_alpha(if light { 0 } else { 40 }), o)), egui::StrokeKind::Inside);
    let bar_h = 24.0 * s;
    let bar = Rect::from_min_size(r.min, vec2(r.width(), bar_h));
    let ink = if light { Color32::from_gray(40) } else { Color32::from_gray(225) };
    let font = theme::semibold(10.0 * s);
    if mac {
        for (i, c) in [Color32::from_rgb(255, 95, 87), Color32::from_rgb(254, 188, 46), Color32::from_rgb(40, 200, 64)].into_iter().enumerate() {
            p.circle_filled(pos2(bar.left() + (12.0 + 13.0 * i as f32) * s, bar.center().y), 4.3 * s, with_a(c, o));
        }
        p.text(bar.center(), Align2::CENTER_CENTER, title, font, with_a(ink, o));
    } else {
        p.text(pos2(bar.left() + 10.0 * s, bar.center().y), Align2::LEFT_CENTER, title, font.clone(), with_a(ink, o));
        p.text(pos2(bar.right() - 10.0 * s, bar.center().y), Align2::RIGHT_CENTER, "—   ☐   ✕", font, with_a(ink, 0.8 * o));
    }
    Rect::from_min_max(pos2(r.left(), bar.bottom()), r.max)
}

/// Cuts `s` to `n` characters with an ellipsis.
fn short(s: &str, n: usize) -> String {
    if s.chars().count() <= n { s.to_owned() } else { format!("{}…", s.chars().take(n.saturating_sub(1)).collect::<String>()) }
}

pub fn overlay(app: &mut App, ctx: &egui::Context, now: f64) {
    demo_open();
    if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, egui::Key::L)) {
        toggle();
    }
    let (tall, mac, moved) = {
        let Ok(mut s) = STATE.lock() else { return };
        if !s.open {
            return;
        }
        let p = ctx.input(|i| i.pointer.hover_pos());
        if p != s.last_pointer {
            s.last_pointer = p;
            s.moved = now;
        }
        (s.tall, s.mac, s.moved)
    };
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        toggle();
        return;
    }
    let screen = ctx.content_rect();
    egui::Area::new(egui::Id::unique("lyrics-show"))
        .order(egui::Order::Foreground)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            ui.set_clip_rect(screen);
            ui.allocate_rect(screen, Sense::click_and_drag());
            ui.painter().rect_filled(screen, 0.0, Color32::from_gray(8));
            let frame = if tall {
                let h = screen.height();
                let w = (h * 9.0 / 16.0).min(screen.width());
                Rect::from_center_size(screen.center(), vec2(w, w * 16.0 / 9.0))
            } else {
                screen
            };
            // The app's own background, in the frame: the art or your picture or video,
            // and the snow. (shell::background leaves the snow drift out while the show's on.)
            let mut fui = ui.new_child(egui::UiBuilder::new().max_rect(frame));
            fui.set_clip_rect(frame);
            super::shell::background(app, &mut fui, frame, now);
            // Design units: 360 wide for the tall frame, 640 for the wide one.
            let s = if tall { frame.width() / 360.0 } else { (frame.width() / 640.0).min(frame.height() / 360.0) };
            scene(app, &mut fui, frame, s, tall, mac, now);
            controls(ui, screen, frame, tall, mac, now - moved);
        });
    ctx.request_repaint();
}

/// The scene for the line being sung.
fn scene(app: &mut App, ui: &mut egui::Ui, frame: Rect, s: f32, tall: bool, mac: bool, now: f64) {
    let p = ui.painter().with_clip_rect(frame);
    // Owned, so the lyrics view below can borrow the app.
    let n = {
        let n = now_line(app);
        (n.line.cloned(), n.nth, n.t, n.none)
    };
    let n = Now2 { line: n.0, nth: n.1, t: n.2, none: n.3 };
    // Where the windows go: in the tall frame, clear of TikTok's caption at the bottom
    // and its buttons on the right.
    let area = if tall {
        Rect::from_min_max(frame.min + vec2(16.0 * s, 70.0 * s), pos2(frame.right() - 56.0 * s, frame.bottom() - 150.0 * s))
    } else {
        Rect::from_center_size(frame.center(), vec2((frame.width() * 0.62).min(560.0 * s), frame.height() * 0.72))
    };
    let cursor_on = (now * 2.0).fract() < 0.5;
    let Some(line) = n.line.as_ref() else {
        // Between lines, or no timed lyrics: a terminal with the song, waiting.
        let t = app.current().map(|t| format!("♪ {} — {}", t.title, t.artist_line())).unwrap_or_default();
        let r = Rect::from_center_size(area.center(), vec2(area.width(), 120.0 * s));
        let body = window(&p, r, if n.none { "ytm-rs — terminal" } else { "terminal" }, mac, false, 1.0, s);
        let mono = FontId::monospace(12.0 * s);
        p.text(body.min + vec2(12.0 * s, 16.0 * s), Align2::LEFT_TOP, short(&t, if tall { 34 } else { 60 }), mono.clone(), Color32::from_gray(200));
        let wait = if n.none { "(no timed lyrics for this song)" } else { "..." };
        p.text(body.min + vec2(12.0 * s, 40.0 * s), Align2::LEFT_TOP, format!("> {wait}{}", if cursor_on { " _" } else { "" }), mono, Color32::from_rgb(166, 227, 161));
        return;
    };
    let t = n.t;
    let open = ((t - line.start) as f32 / 1000.0).max(0.0);
    let prog = ((t - line.start) as f32 / line.dur.max(1) as f32).clamp(0.0, 1.0);
    let big_size = 28.0 * s;
    match n.nth % 4 {
        // Code editor, then its terminal.
        0 => {
            let body = window(&p, area, "loi_bai_hat.py — Code", mac, false, open, s);
            let mono = FontId::monospace(11.0 * s);
            let lx = body.left() + 10.0 * s;
            let cx = body.left() + 30.0 * s;
            for (i, y) in [18.0, 36.0].iter().enumerate() {
                p.text(pos2(lx, body.top() + y * s), Align2::LEFT_CENTER, (i + 1).to_string(), mono.clone(), Color32::from_gray(110));
            }
            p.text(pos2(cx, body.top() + 18.0 * s), Align2::LEFT_CENTER, "import time", mono.clone(), Color32::from_rgb(137, 180, 250));
            // Typed in the first third of the line.
            let code = format!("print(\"{}\")", line.text);
            let typed: String = code.chars().take(((prog * 3.0).min(1.0) * code.chars().count() as f32) as usize).collect();
            let shown = short(&typed, if tall { 30 } else { 52 });
            let r = p.text(pos2(cx, body.top() + 36.0 * s), Align2::LEFT_CENTER, &shown, mono.clone(), Color32::from_rgb(166, 227, 161));
            if prog < 0.34 && cursor_on {
                p.rect_filled(Rect::from_min_size(pos2(r.right() + 1.0, r.top()), vec2(1.5 * s, r.height())), 0.0, Color32::WHITE);
            }
            // The terminal, under the code.
            let term = Rect::from_min_max(pos2(body.left(), body.top() + 56.0 * s), body.max);
            p.rect_filled(term, 0.0, Color32::from_rgba_unmultiplied(10, 10, 16, 200));
            p.text(term.min + vec2(10.0 * s, 8.0 * s), Align2::LEFT_TOP, "TERMINAL", theme::semibold(8.0 * s), Color32::from_gray(120));
            p.text(term.min + vec2(10.0 * s, 24.0 * s), Align2::LEFT_TOP, "> python loi_bai_hat.py", mono, Color32::from_rgb(166, 227, 161));
            let out = Rect::from_min_max(term.min + vec2(12.0 * s, 40.0 * s), term.max - vec2(12.0 * s, 4.0 * s));
            lyrics_view(app, ui, out, big_size, None, now);
        }
        // A folder opens; a folder per word pops up as it's sung.
        1 => {
            let title = format!("{} › {}", if mac { "Music" } else { "Nhạc" }, short(&line.text, if tall { 22 } else { 40 }));
            let body = window(&p, area, &title, mac, false, open, s);
            let words = word_starts(line);
            // The lyrics in a pane along the bottom, under the folders.
            let pane = Rect::from_min_max(pos2(body.left(), body.bottom() - body.height() * 0.36), body.max);
            p.rect_filled(pane, 0.0, Color32::from_rgba_unmultiplied(0, 0, 0, 90));
            p.hline(pane.x_range(), pane.top(), Stroke::new(1.0, Color32::from_white_alpha(30)));
            lyrics_view(app, ui, pane.shrink2(vec2(12.0 * s, 4.0 * s)), 22.0 * s, None, now);
            // As many folders a row as keeps two rows clear of the pane.
            let cols = if tall { 3 } else { 7 };
            let cell = vec2(body.width() / cols as f32, ((pane.top() - body.top() - 20.0 * s) / 2.0).min(96.0 * s));
            for (i, (w, start)) in words.iter().enumerate() {
                let age = (t - start) as f32 / 1000.0;
                if age < 0.0 {
                    continue;
                }
                let a = ease(age * 4.0);
                let c = body.min + vec2(cell.x * ((i % cols) as f32 + 0.5), 20.0 * s + cell.y * (i / cols) as f32);
                let sc = 0.6 + 0.4 * a;
                let fw = 56.0 * s * sc;
                let fh = 40.0 * s * sc;
                let top = pos2(c.x - fw / 2.0, c.y + 6.0 * s);
                p.rect_filled(Rect::from_min_size(top, vec2(fw * 0.45, fh * 0.3)), 3.0 * s, with_a(Color32::from_rgb(246, 198, 78), a));
                p.rect_filled(Rect::from_min_size(top + vec2(0.0, fh * 0.18), vec2(fw, fh * 0.82)), 4.0 * s, with_a(Color32::from_rgb(232, 179, 57), a));
                // The word being sung is lit; the rest settle down.
                let next = words.get(i + 1).map_or(line.end(), |n| n.1);
                let lit = t < next;
                let font = if lit { theme::bold(14.0 * s) } else { theme::semibold(12.0 * s) };
                p.text(pos2(c.x, top.y + fh + 8.0 * s), Align2::CENTER_TOP, short(w, 12), font, with_a(Color32::WHITE, a * if lit { 1.0 } else { 0.75 }));
            }
        }
        // Notepad types the line as it's sung.
        2 => {
            let title = if mac { "TextEdit — untitled.txt" } else { "Notepad — khong_ten.txt" };
            let r = Rect::from_center_size(area.center(), vec2(area.width(), area.height().min(300.0 * s)));
            let body = window(&p, r, title, mac, true, open, s);
            let menu = Rect::from_min_size(body.min, vec2(body.width(), 18.0 * s));
            p.rect_filled(menu, 0.0, Color32::from_gray(238));
            if !mac {
                p.text(menu.left_center() + vec2(8.0 * s, 0.0), Align2::LEFT_CENTER, "Tệp   Chỉnh sửa   Xem", theme::regular(9.0 * s), Color32::from_gray(80));
            }
            let page = Rect::from_min_max(pos2(body.left() + 14.0 * s, menu.bottom() + 4.0 * s), body.max - vec2(14.0 * s, 4.0 * s));
            lyrics_view(app, ui, page, 26.0 * s, Some(Color32::from_gray(25)), now);
        }
        // A notification per word; then the whole line in a dialog.
        _ => {
            let words = word_starts(line);
            let toast = vec2((area.width()).min(250.0 * s), 42.0 * s);
            let shown: Vec<_> = words.iter().filter(|(_, st)| t >= *st).collect();
            let keep = 6;
            for (k, (w, st)) in shown.iter().rev().take(keep).enumerate() {
                let a = ease((t - st) as f32 / 1000.0 * 4.0);
                let y = area.bottom() - (k as f32 + 1.0) * (toast.y + 8.0 * s) + (1.0 - a) * 16.0 * s;
                let x = area.right() - toast.x + (1.0 - a) * 30.0 * s;
                let r = Rect::from_min_size(pos2(x, y), toast);
                let bg = if mac { Color32::from_rgba_unmultiplied(245, 245, 248, 235) } else { Color32::from_rgba_unmultiplied(32, 32, 38, 240) };
                p.rect_filled(r.translate(vec2(0.0, 4.0 * s)), 8.0 * s, with_a(Color32::BLACK, 0.2 * a));
                p.rect_filled(r, 8.0 * s, with_a(bg, a));
                p.rect_filled(Rect::from_min_size(r.min + vec2(8.0 * s, 10.0 * s), vec2(22.0 * s, 22.0 * s)), 5.0 * s, with_a(Color32::from_rgb(239, 68, 68), a));
                let ink = if mac { Color32::from_gray(20) } else { Color32::WHITE };
                p.text(r.min + vec2(38.0 * s, 9.0 * s), Align2::LEFT_TOP, "ytm-rs · now", theme::regular(8.0 * s), with_a(ink, 0.6 * a));
                p.text(r.min + vec2(38.0 * s, 20.0 * s), Align2::LEFT_TOP, short(w, 24), theme::bold(14.0 * s), with_a(ink, a));
            }
            if prog > 0.8 {
                let a = ease((prog - 0.8) * 6.0);
                p.rect_filled(frame, 0.0, with_a(Color32::BLACK, 0.3 * a));
                let r = Rect::from_center_size(area.center() - vec2(0.0, area.height() * 0.15), vec2(area.width(), 130.0 * s));
                let body = window(&p, r, "ytm-rs", mac, true, (prog - 0.8) * 2.0, s);
                let g = wrapped(ui, &line.text, theme::bold(18.0 * s), with_a(Color32::from_gray(25), a), body.width() - 28.0 * s);
                p.galley(body.min + vec2(14.0 * s, 14.0 * s), g, Color32::from_gray(25));
                let ok = Rect::from_min_size(pos2(body.right() - 74.0 * s, body.bottom() - 34.0 * s), vec2(60.0 * s, 24.0 * s));
                p.rect_filled(ok, 4.0 * s, with_a(Color32::from_rgb(0, 103, 192), a));
                p.text(ok.center(), Align2::CENTER_CENTER, "OK", theme::semibold(10.0 * s), with_a(Color32::WHITE, a));
            }
        }
    }
}

/// Frame (tall or wide), window look (Windows or macOS) and close: faded out while the
/// pointer rests, so they stay out of a recording.
fn controls(ui: &mut egui::Ui, screen: Rect, frame: Rect, tall: bool, mac: bool, idle: f64) {
    let alpha = (1.0 - ((idle - 1.5) / 0.6).clamp(0.0, 1.0)) as f32;
    if alpha <= 0.0 {
        ui.ctx().set_cursor_icon(egui::CursorIcon::None);
        return;
    }
    let at = if tall && frame.left() - screen.left() > 190.0 { screen.min + vec2(16.0, 16.0) } else { frame.min + vec2(12.0, 12.0) };
    let mut c = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(at, vec2(180.0, 200.0))).layout(egui::Layout::top_down(egui::Align::LEFT)));
    c.multiply_opacity(alpha);
    egui::Frame::new().fill(theme::shade(0.55)).corner_radius(10.0).inner_margin(10.0).show(&mut c, |c| {
        c.label(egui::RichText::new(crate::tr!("lyricshow-title")).font(theme::semibold(13.0)).color(Color32::WHITE));
        c.add_space(4.0);
        c.horizontal(|c| {
            if c.selectable_label(tall, crate::tr!("lyricshow-tall")).clicked()
                && let Ok(mut s) = STATE.lock()
            {
                s.tall = true;
            }
            if c.selectable_label(!tall, crate::tr!("lyricshow-wide")).clicked()
                && let Ok(mut s) = STATE.lock()
            {
                s.tall = false;
            }
        });
        c.horizontal(|c| {
            if c.selectable_label(!mac, "Windows").clicked()
                && let Ok(mut s) = STATE.lock()
            {
                s.mac = false;
            }
            if c.selectable_label(mac, "macOS").clicked()
                && let Ok(mut s) = STATE.lock()
            {
                s.mac = true;
            }
        });
        c.add_space(4.0);
        if c.button(crate::tr!("lyricshow-close")).clicked() {
            toggle();
        }
        c.label(egui::RichText::new(crate::tr!("lyricshow-hint")).font(theme::regular(10.0)).color(Color32::from_gray(190)));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(text: &str, start: i32, dur: i32, parts: &[(&str, i32, i32)]) -> Line {
        Line {
            start,
            dur,
            text: text.into(),
            parts: parts.iter().map(|(t, s, d)| crate::lyrics::Part { start: *s, dur: *d, text: (*t).into(), bg: false }).collect(),
            ..Default::default()
        }
    }

    #[test]
    fn a_line_without_word_timing_spreads_its_words() {
        let l = line("a b", 1000, 2000, &[]);
        assert_eq!(word_starts(&l), vec![("a".to_owned(), 1000), ("b".to_owned(), 1700)]);
    }

    #[test]
    fn words_start_with_their_timed_parts() {
        // "Gió mang" with a part per word (and the space in the first one).
        let l = line("Gió mang", 0, 2000, &[("Gió ", 0, 500), ("mang", 1000, 500)]);
        assert_eq!(word_starts(&l), vec![("Gió".to_owned(), 0), ("mang".to_owned(), 1000)]);
    }
}
