//! Pure-Rust font discovery and compact glyph-cached text renderer using `fontdue`.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use fontdue::{Font, FontSettings, Metrics};

use crate::theme::Canvas;

pub struct CachedGlyph {
    pub metrics: Metrics,
    pub bitmap: Vec<u8>,
}

pub struct FontEngine {
    mono: Option<Font>,
    ui: Option<Font>,
    cache: HashMap<(u16, char, bool), CachedGlyph>,
}

impl FontEngine {
    pub fn new() -> Self {
        let mono_path = find_system_font(&[
            "DejaVuSansMono.ttf",
            "LiberationMono-Regular.ttf",
            "NotoSansMono-Regular.ttf",
            "UbuntuMono-R.ttf",
            "UbuntuMono-Regular.ttf",
            "JetBrainsMono-Regular.ttf",
            "Hack-Regular.ttf",
            "FreeMono.ttf",
        ], true);

        let ui_path = find_system_font(&[
            "segoeui.ttf",
            "LiberationSans-Regular.ttf",
            "DejaVuSans.ttf",
            "NotoSans-Regular.ttf",
            "Ubuntu-R.ttf",
            "Ubuntu-Regular.ttf",
            "FreeSans.ttf",
        ], false);

        let mono = mono_path.and_then(|p| load_font(&p));
        let ui = ui_path.and_then(|p| load_font(&p));

        Self {
            mono,
            ui,
            cache: HashMap::with_capacity(256),
        }
    }

    pub fn clear_cache_if_large(&mut self) {
        if self.cache.len() > 2048 {
            self.cache.clear();
        }
    }

    fn get_glyph(&mut self, ch: char, size: f32, is_mono: bool) -> Option<&CachedGlyph> {
        let size_key = (size * 10.0) as u16;
        let key = (size_key, ch, is_mono);
        if !self.cache.contains_key(&key) {
            let font = if is_mono {
                self.mono.as_ref().or(self.ui.as_ref())?
            } else {
                self.ui.as_ref().or(self.mono.as_ref())?
            };
            let (metrics, bitmap) = font.rasterize(ch, size);
            self.cache.insert(key, CachedGlyph { metrics, bitmap });
        }
        self.cache.get(&key)
    }

    pub fn char_advance(&mut self, ch: char, size: f32, is_mono: bool) -> f32 {
        if ch == '\t' {
            return self.char_advance(' ', size, is_mono) * 4.0;
        }
        if let Some(g) = self.get_glyph(ch, size, is_mono) {
            g.metrics.advance_width
        } else {
            size * 0.6
        }
    }

    pub fn measure_text(&mut self, text: &str, size: f32, is_mono: bool) -> i32 {
        let mut w = 0.0f32;
        for ch in text.chars() {
            w += self.char_advance(ch, size, is_mono);
        }
        w.ceil() as i32
    }

    pub fn line_height(&self, size: f32) -> i32 {
        (size * 1.35).ceil() as i32
    }

    pub fn draw_text(
        &mut self,
        canvas: &mut Canvas,
        x: i32,
        y: i32,
        text: &str,
        size: f32,
        color: u32,
        is_mono: bool,
    ) -> i32 {
        let baseline = y + (size * 0.95).round() as i32;
        let mut pen_x = x as f32;
        for ch in text.chars() {
            if ch == '\t' {
                pen_x += self.char_advance(' ', size, is_mono) * 4.0;
                continue;
            }
            if let Some(g) = self.get_glyph(ch, size, is_mono) {
                let gx = pen_x.round() as i32 + g.metrics.xmin;
                let gy = baseline - g.metrics.height as i32 - g.metrics.ymin;
                let w = g.metrics.width;
                let h = g.metrics.height;
                for row in 0..h {
                    for col in 0..w {
                        let alpha = g.bitmap[row * w + col];
                        if alpha > 0 {
                            canvas.blend_pixel(gx + col as i32, gy + row as i32, color, alpha);
                        }
                    }
                }
                pen_x += g.metrics.advance_width;
            } else {
                // Minimal fallback box if no TTF font exists on system
                canvas.fill_rect(pen_x.round() as i32 + 1, y + 3, (size * 0.45) as i32, (size * 0.7) as i32, color);
                pen_x += size * 0.6;
            }
        }
        (pen_x.round() as i32) - x
    }
}

fn load_font(path: &Path) -> Option<Font> {
    let bytes = fs::read(path).ok()?;
    Font::from_bytes(bytes, FontSettings::default()).ok()
}

fn find_system_font(preferred_names: &[&str], want_mono: bool) -> Option<PathBuf> {
    let mut roots = vec![
        PathBuf::from("/usr/share/fonts"),
        PathBuf::from("/usr/local/share/fonts"),
    ];
    if let Ok(home) = std::env::var("HOME") {
        roots.push(PathBuf::from(&home).join(".local/share/fonts"));
        roots.push(PathBuf::from(&home).join(".fonts"));
    }

    let mut all_ttfs = Vec::new();
    for root in roots {
        if root.exists() {
            collect_ttfs(&root, &mut all_ttfs, 0);
        }
    }

    for pref in preferred_names {
        if let Some(p) = all_ttfs.iter().find(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .map(|n| n.eq_ignore_ascii_case(pref))
                .unwrap_or(false)
        }) {
            return Some(p.clone());
        }
    }

    // Secondary heuristic match
    let needle = if want_mono { "mono" } else { "sans" };
    if let Some(p) = all_ttfs.iter().find(|p| {
        let s = p.to_string_lossy().to_lowercase();
        s.contains(needle) && !s.contains("bold") && !s.contains("italic") && !s.contains("oblique")
    }) {
        return Some(p.clone());
    }

    all_ttfs.into_iter().next()
}

fn collect_ttfs(dir: &Path, out: &mut Vec<PathBuf>, depth: usize) {
    if depth > 4 || out.len() > 256 {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_ttfs(&path, out, depth + 1);
        } else if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
            if ext.eq_ignore_ascii_case("ttf") || ext.eq_ignore_ascii_case("otf") {
                out.push(path);
            }
        }
    }
}
