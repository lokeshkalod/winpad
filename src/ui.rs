//! Windows Notepad UI components: Menu Bar, Dropdowns, Status Bar, Scrollbar, and Modal Dialogs.

use std::fs;
use std::path::PathBuf;

use crate::font::FontEngine;
use crate::theme::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum MenuAction {
    New,
    NewWindow,
    Open,
    Save,
    SaveAs,
    Exit,
    Undo,
    Cut,
    Copy,
    Paste,
    Delete,
    Find,
    FindNext,
    Replace,
    GoTo,
    SelectAll,
    TimeDate,
    ToggleWordWrap,
    ZoomIn,
    ZoomOut,
    ZoomReset,
    ToggleStatusBar,
    About,
}

pub struct MenuItem {
    pub label: &'static str,
    pub shortcut: &'static str,
    pub action: Option<MenuAction>,
    pub checked: Option<bool>,
}

pub fn top_menus() -> &'static [&'static str] {
    &["File", "Edit", "Format", "View", "Help"]
}

pub fn top_menu_rects(fonts: &mut FontEngine) -> Vec<(i32, i32)> {
    let mut x = 2;
    let mut rects = Vec::with_capacity(5);
    for &name in top_menus() {
        let w = fonts.measure_text(name, 12.5, false) + 16;
        rects.push((x, w));
        x += w;
    }
    rects
}

pub fn dropdown_items(menu_idx: usize, word_wrap: bool, status_bar: bool) -> Vec<MenuItem> {
    match menu_idx {
        0 => vec![
            MenuItem { label: "New", shortcut: "Ctrl+N", action: Some(MenuAction::New), checked: None },
            MenuItem { label: "New Window", shortcut: "Ctrl+Shift+N", action: Some(MenuAction::NewWindow), checked: None },
            MenuItem { label: "Open...", shortcut: "Ctrl+O", action: Some(MenuAction::Open), checked: None },
            MenuItem { label: "Save", shortcut: "Ctrl+S", action: Some(MenuAction::Save), checked: None },
            MenuItem { label: "Save As...", shortcut: "Ctrl+Shift+S", action: Some(MenuAction::SaveAs), checked: None },
            MenuItem { label: "---", shortcut: "", action: None, checked: None },
            MenuItem { label: "Exit", shortcut: "Ctrl+Q", action: Some(MenuAction::Exit), checked: None },
        ],
        1 => vec![
            MenuItem { label: "Undo", shortcut: "Ctrl+Z", action: Some(MenuAction::Undo), checked: None },
            MenuItem { label: "---", shortcut: "", action: None, checked: None },
            MenuItem { label: "Cut", shortcut: "Ctrl+X", action: Some(MenuAction::Cut), checked: None },
            MenuItem { label: "Copy", shortcut: "Ctrl+C", action: Some(MenuAction::Copy), checked: None },
            MenuItem { label: "Paste", shortcut: "Ctrl+V", action: Some(MenuAction::Paste), checked: None },
            MenuItem { label: "Delete", shortcut: "Del", action: Some(MenuAction::Delete), checked: None },
            MenuItem { label: "---", shortcut: "", action: None, checked: None },
            MenuItem { label: "Find...", shortcut: "Ctrl+F", action: Some(MenuAction::Find), checked: None },
            MenuItem { label: "Find Next", shortcut: "F3", action: Some(MenuAction::FindNext), checked: None },
            MenuItem { label: "Replace...", shortcut: "Ctrl+H", action: Some(MenuAction::Replace), checked: None },
            MenuItem { label: "Go To...", shortcut: "Ctrl+G", action: Some(MenuAction::GoTo), checked: None },
            MenuItem { label: "---", shortcut: "", action: None, checked: None },
            MenuItem { label: "Select All", shortcut: "Ctrl+A", action: Some(MenuAction::SelectAll), checked: None },
            MenuItem { label: "Time/Date", shortcut: "F5", action: Some(MenuAction::TimeDate), checked: None },
        ],
        2 => vec![
            MenuItem { label: "Word Wrap", shortcut: "", action: Some(MenuAction::ToggleWordWrap), checked: Some(word_wrap) },
            MenuItem { label: "Zoom In", shortcut: "Ctrl++", action: Some(MenuAction::ZoomIn), checked: None },
            MenuItem { label: "Zoom Out", shortcut: "Ctrl+-", action: Some(MenuAction::ZoomOut), checked: None },
            MenuItem { label: "Restore Default Zoom", shortcut: "Ctrl+0", action: Some(MenuAction::ZoomReset), checked: None },
        ],
        3 => vec![
            MenuItem { label: "Status Bar", shortcut: "", action: Some(MenuAction::ToggleStatusBar), checked: Some(status_bar) },
        ],
        4 => vec![
            MenuItem { label: "About Notepad", shortcut: "", action: Some(MenuAction::About), checked: None },
        ],
        _ => Vec::new(),
    }
}

pub fn dropdown_bounds(menu_idx: usize, menu_rects: &[(i32, i32)], items: &[MenuItem]) -> (i32, i32, i32, i32) {
    let x = menu_rects.get(menu_idx).map(|r| r.0).unwrap_or(2);
    let y = MENUBAR_H;
    let w = 225;
    let mut h = 6;
    for it in items {
        h += if it.label == "---" { 9 } else { 24 };
    }
    (x, y, w, h)
}

#[derive(Clone, PartialEq, Eq)]
pub enum DialogKind {
    None,
    Find {
        query: String,
        match_case: bool,
        not_found: bool,
    },
    Replace {
        query: String,
        replacement: String,
        match_case: bool,
        active_field: usize, // 0 = query, 1 = replacement
        status: String,
    },
    GoTo {
        line_input: String,
    },
    FilePicker {
        is_save: bool,
        dir: PathBuf,
        entries: Vec<(String, bool)>, // (name, is_dir)
        selected: Option<usize>,
        filename: String,
        scroll: usize,
        error: String,
    },
    ConfirmUnsaved {
        pending: PendingAction,
    },
    About,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PendingAction {
    New,
    Open,
    Exit,
}

impl DialogKind {
    pub fn open_file_picker(is_save: bool, current_path: Option<&PathBuf>) -> Self {
        let dir = current_path
            .and_then(|p| p.parent())
            .map(|p| p.to_path_buf())
            .or_else(|| std::env::current_dir().ok())
            .unwrap_or_else(|| PathBuf::from("/"));
        let filename = current_path
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str())
            .unwrap_or(if is_save { "Untitled.txt" } else { "" })
            .to_string();
        let entries = read_dir_entries(&dir);
        DialogKind::FilePicker {
            is_save,
            dir,
            entries,
            selected: None,
            filename,
            scroll: 0,
            error: String::new(),
        }
    }
}

pub fn read_dir_entries(dir: &PathBuf) -> Vec<(String, bool)> {
    let mut dirs = Vec::new();
    let mut files = Vec::new();
    if dir.parent().is_some() {
        dirs.push(("..".to_string(), true));
    }
    if let Ok(rd) = fs::read_dir(dir) {
        for entry in rd.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') {
                continue;
            }
            let is_dir = entry.file_type().map(|t| t.is_dir()).unwrap_or(false);
            if is_dir {
                dirs.push((name, true));
            } else {
                files.push((name, false));
            }
        }
    }
    dirs[if dir.parent().is_some() { 1 } else { 0 }..].sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));
    files.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));
    dirs.extend(files);
    dirs
}

pub fn draw_menubar(
    canvas: &mut Canvas,
    fonts: &mut FontEngine,
    menu_rects: &[(i32, i32)],
    hover_menu: Option<usize>,
    open_menu: Option<usize>,
) {
    let w = canvas.width as i32;
    canvas.fill_rect(0, 0, w, MENUBAR_H, BG_MENUBAR);
    canvas.fill_rect(0, MENUBAR_H - 1, w, 1, BORDER_MENUBAR);

    for (i, &name) in top_menus().iter().enumerate() {
        let (mx, mw) = menu_rects[i];
        if open_menu == Some(i) || hover_menu == Some(i) {
            canvas.fill_rect(mx, 2, mw, MENUBAR_H - 4, BG_MENU_HOVER);
            canvas.stroke_rect(mx, 2, mw, MENUBAR_H - 4, BORDER_MENU_HOVER);
        }
        fonts.draw_text(canvas, mx + 8, 5, name, 12.5, FG_TEXT, false);
    }
}

pub fn draw_dropdown(
    canvas: &mut Canvas,
    fonts: &mut FontEngine,
    menu_idx: usize,
    menu_rects: &[(i32, i32)],
    items: &[MenuItem],
    hover_item: Option<usize>,
) {
    let (dx, dy, dw, dh) = dropdown_bounds(menu_idx, menu_rects, items);
    // Subtle drop shadow
    canvas.fill_rect(dx + 2, dy + 2, dw, dh, 0xDDDDDD);
    canvas.fill_rect(dx, dy, dw, dh, BG_DROPDOWN);
    canvas.stroke_rect(dx, dy, dw, dh, BORDER_DROPDOWN);

    let mut cy = dy + 3;
    for (i, it) in items.iter().enumerate() {
        if it.label == "---" {
            canvas.fill_rect(dx + 26, cy + 4, dw - 32, 1, SEPARATOR_COLOR);
            cy += 9;
            continue;
        }
        if hover_item == Some(i) {
            canvas.fill_rect(dx + 2, cy, dw - 4, 23, BG_DROPDOWN_HOVER);
        }
        if it.checked == Some(true) {
            fonts.draw_text(canvas, dx + 8, cy + 4, "✓", 12.0, FG_TEXT, false);
        }
        fonts.draw_text(canvas, dx + 26, cy + 4, it.label, 12.5, FG_TEXT, false);
        if !it.shortcut.is_empty() {
            let sw = fonts.measure_text(it.shortcut, 11.5, false);
            fonts.draw_text(canvas, dx + dw - sw - 12, cy + 5, it.shortcut, 11.5, FG_MUTED, false);
        }
        cy += 24;
    }
}

pub fn draw_statusbar(
    canvas: &mut Canvas,
    fonts: &mut FontEngine,
    line: usize,
    col: usize,
    zoom_pct: u32,
    line_ending: &str,
) {
    let w = canvas.width as i32;
    let h = canvas.height as i32;
    let y = h - STATUSBAR_H;
    canvas.fill_rect(0, y, w, STATUSBAR_H, BG_STATUSBAR);
    canvas.fill_rect(0, y, w, 1, BORDER_STATUSBAR);

    // Right-aligned Windows Notepad status segments
    let seg_enc = "UTF-8";
    let seg_eol = line_ending;
    let seg_zoom = format!("{}%", zoom_pct);
    let seg_pos = format!("Ln {}, Col {}", line + 1, col + 1);

    let mut rx = w - 10;
    let segments = [
        (seg_enc, 90),
        (seg_eol, 115),
        (seg_zoom.as_str(), 58),
        (seg_pos.as_str(), 140),
    ];
    for (txt, seg_w) in segments {
        let sx = rx - seg_w;
        if sx > 10 {
            canvas.fill_rect(sx, y + 3, 1, STATUSBAR_H - 6, BORDER_STATUSBAR);
            fonts.draw_text(canvas, sx + 10, y + 4, txt, 12.0, FG_TEXT, false);
        }
        rx = sx;
    }
}

pub fn draw_button(
    canvas: &mut Canvas,
    fonts: &mut FontEngine,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    label: &str,
    hovered: bool,
) {
    let bg = if hovered { BTN_HOVER_BG } else { BTN_BG };
    let border = if hovered { BTN_HOVER_BORDER } else { BTN_BORDER };
    canvas.fill_rect(x, y, w, h, bg);
    canvas.stroke_rect(x, y, w, h, border);
    let tw = fonts.measure_text(label, 12.0, false);
    fonts.draw_text(canvas, x + (w - tw) / 2, y + (h - 14) / 2, label, 12.0, FG_TEXT, false);
}

pub fn draw_input_box(
    canvas: &mut Canvas,
    fonts: &mut FontEngine,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    text: &str,
    focused: bool,
) {
    canvas.fill_rect(x, y, w, h, INPUT_BG);
    canvas.stroke_rect(x, y, w, h, if focused { INPUT_FOCUS_BORDER } else { INPUT_BORDER });
    // Clip visually by truncating left if long
    let max_chars = ((w - 10) / 7).max(4) as usize;
    let display: String = if text.chars().count() > max_chars {
        text.chars().skip(text.chars().count() - max_chars).collect()
    } else {
        text.to_string()
    };
    let tw = fonts.draw_text(canvas, x + 6, y + (h - 14) / 2, &display, 12.5, FG_TEXT, false);
    if focused {
        canvas.fill_rect(x + 6 + tw + 1, y + 4, 1, h - 8, CURSOR_COLOR);
    }
}

pub fn draw_dialog(
    canvas: &mut Canvas,
    fonts: &mut FontEngine,
    dialog: &DialogKind,
    mouse_x: i32,
    mouse_y: i32,
) {
    let cw = canvas.width as i32;
    let ch = canvas.height as i32;

    match dialog {
        DialogKind::None => {}
        DialogKind::Find { query, match_case, not_found } => {
            let dw = 380;
            let dh = 128;
            let dx = (cw - dw) / 2;
            let dy = 60;
            draw_dialog_frame(canvas, fonts, dx, dy, dw, dh, "Find");
            fonts.draw_text(canvas, dx + 14, dy + 42, "Find what:", 12.5, FG_TEXT, false);
            draw_input_box(canvas, fonts, dx + 85, dy + 38, 195, 24, query, true);

            // Match case checkbox
            let cx = dx + 14;
            let cy = dy + 80;
            canvas.fill_rect(cx, cy, 14, 14, INPUT_BG);
            canvas.stroke_rect(cx, cy, 14, 14, INPUT_BORDER);
            if *match_case {
                fonts.draw_text(canvas, cx + 2, cy - 1, "✓", 12.0, FG_TEXT, false);
            }
            fonts.draw_text(canvas, cx + 20, cy, "Match case", 12.0, FG_TEXT, false);
            if *not_found {
                fonts.draw_text(canvas, dx + 125, cy, "Cannot find text", 12.0, 0xC42B1C, false);
            }

            let h_find = point_in(mouse_x, mouse_y, dx + 290, dy + 37, 76, 25);
            let h_cancel = point_in(mouse_x, mouse_y, dx + 290, dy + 70, 76, 25);
            draw_button(canvas, fonts, dx + 290, dy + 37, 76, 25, "Find Next", h_find);
            draw_button(canvas, fonts, dx + 290, dy + 70, 76, 25, "Cancel", h_cancel);
        }
        DialogKind::Replace { query, replacement, match_case, active_field, status } => {
            let dw = 400;
            let dh = 164;
            let dx = (cw - dw) / 2;
            let dy = 60;
            draw_dialog_frame(canvas, fonts, dx, dy, dw, dh, "Replace");
            fonts.draw_text(canvas, dx + 14, dy + 42, "Find what:", 12.5, FG_TEXT, false);
            draw_input_box(canvas, fonts, dx + 100, dy + 38, 195, 24, query, *active_field == 0);
            fonts.draw_text(canvas, dx + 14, dy + 74, "Replace with:", 12.5, FG_TEXT, false);
            draw_input_box(canvas, fonts, dx + 100, dy + 70, 195, 24, replacement, *active_field == 1);

            let cx = dx + 14;
            let cy = dy + 114;
            canvas.fill_rect(cx, cy, 14, 14, INPUT_BG);
            canvas.stroke_rect(cx, cy, 14, 14, INPUT_BORDER);
            if *match_case {
                fonts.draw_text(canvas, cx + 2, cy - 1, "✓", 12.0, FG_TEXT, false);
            }
            fonts.draw_text(canvas, cx + 20, cy, "Match case", 12.0, FG_TEXT, false);
            if !status.is_empty() {
                fonts.draw_text(canvas, dx + 125, cy, status, 12.0, FG_MUTED, false);
            }

            let h_fn = point_in(mouse_x, mouse_y, dx + 305, dy + 37, 82, 24);
            let h_rp = point_in(mouse_x, mouse_y, dx + 305, dy + 66, 82, 24);
            let h_ra = point_in(mouse_x, mouse_y, dx + 305, dy + 95, 82, 24);
            let h_ca = point_in(mouse_x, mouse_y, dx + 305, dy + 124, 82, 24);
            draw_button(canvas, fonts, dx + 305, dy + 37, 82, 24, "Find Next", h_fn);
            draw_button(canvas, fonts, dx + 305, dy + 66, 82, 24, "Replace", h_rp);
            draw_button(canvas, fonts, dx + 305, dy + 95, 82, 24, "Replace All", h_ra);
            draw_button(canvas, fonts, dx + 305, dy + 124, 82, 24, "Cancel", h_ca);
        }
        DialogKind::GoTo { line_input } => {
            let dw = 260;
            let dh = 122;
            let dx = (cw - dw) / 2;
            let dy = (ch - dh) / 2;
            draw_dialog_frame(canvas, fonts, dx, dy, dw, dh, "Go To Line");
            fonts.draw_text(canvas, dx + 14, dy + 38, "Line number:", 12.5, FG_TEXT, false);
            draw_input_box(canvas, fonts, dx + 14, dy + 58, 232, 24, line_input, true);
            let h_go = point_in(mouse_x, mouse_y, dx + 82, dy + 90, 76, 24);
            let h_ca = point_in(mouse_x, mouse_y, dx + 170, dy + 90, 76, 24);
            draw_button(canvas, fonts, dx + 82, dy + 90, 76, 24, "Go To", h_go);
            draw_button(canvas, fonts, dx + 170, dy + 90, 76, 24, "Cancel", h_ca);
        }
        DialogKind::FilePicker { is_save, dir, entries, selected, filename, scroll, error } => {
            let dw = 480.min(cw - 40);
            let dh = 360.min(ch - 40);
            let dx = (cw - dw) / 2;
            let dy = (ch - dh) / 2;
            let title = if *is_save { "Save As" } else { "Open" };
            draw_dialog_frame(canvas, fonts, dx, dy, dw, dh, title);

            let dir_str = dir.to_string_lossy();
            fonts.draw_text(canvas, dx + 14, dy + 34, &dir_str, 11.5, FG_MUTED, false);

            // File list box
            let lx = dx + 14;
            let ly = dy + 54;
            let lw = dw - 28;
            let lh = dh - 134;
            canvas.fill_rect(lx, ly, lw, lh, INPUT_BG);
            canvas.stroke_rect(lx, ly, lw, lh, INPUT_BORDER);

            let row_h = 20;
            let visible_rows = (lh / row_h) as usize;
            for (vi, (idx, (name, is_dir))) in entries.iter().enumerate().skip(*scroll).take(visible_rows).enumerate() {
                let ry = ly + 2 + (vi as i32) * row_h;
                let is_sel = *selected == Some(idx);
                if is_sel {
                    canvas.fill_rect(lx + 1, ry, lw - 2, row_h, BG_SELECTION);
                }
                let fg = if is_sel { FG_SELECTION } else { FG_TEXT };
                let label = if *is_dir { format!("[DIR] {}", name) } else { name.clone() };
                fonts.draw_text(canvas, lx + 8, ry + 3, &label, 12.0, fg, false);
            }

            let fy = dy + dh - 72;
            fonts.draw_text(canvas, dx + 14, fy + 4, "File name:", 12.0, FG_TEXT, false);
            draw_input_box(canvas, fonts, dx + 82, fy, dw - 96, 24, filename, true);

            if !error.is_empty() {
                fonts.draw_text(canvas, dx + 14, dy + dh - 36, error, 11.5, 0xC42B1C, false);
            }

            let ok_label = if *is_save { "Save" } else { "Open" };
            let h_ok = point_in(mouse_x, mouse_y, dx + dw - 178, dy + dh - 36, 76, 24);
            let h_ca = point_in(mouse_x, mouse_y, dx + dw - 90, dy + dh - 36, 76, 24);
            draw_button(canvas, fonts, dx + dw - 178, dy + dh - 36, 76, 24, ok_label, h_ok);
            draw_button(canvas, fonts, dx + dw - 90, dy + dh - 36, 76, 24, "Cancel", h_ca);
        }
        DialogKind::ConfirmUnsaved { .. } => {
            let dw = 360;
            let dh = 128;
            let dx = (cw - dw) / 2;
            let dy = (ch - dh) / 2;
            draw_dialog_frame(canvas, fonts, dx, dy, dw, dh, "Notepad");
            fonts.draw_text(
                canvas,
                dx + 18,
                dy + 44,
                "Do you want to save changes?",
                13.5,
                0x003399,
                false,
            );
            let h_s = point_in(mouse_x, mouse_y, dx + 80, dy + 88, 82, 26);
            let h_d = point_in(mouse_x, mouse_y, dx + 170, dy + 88, 92, 26);
            let h_c = point_in(mouse_x, mouse_y, dx + 270, dy + 88, 76, 26);
            draw_button(canvas, fonts, dx + 80, dy + 88, 82, 26, "Save", h_s);
            draw_button(canvas, fonts, dx + 170, dy + 88, 92, 26, "Don't Save", h_d);
            draw_button(canvas, fonts, dx + 270, dy + 88, 76, 26, "Cancel", h_c);
        }
        DialogKind::About => {
            let dw = 340;
            let dh = 170;
            let dx = (cw - dw) / 2;
            let dy = (ch - dh) / 2;
            draw_dialog_frame(canvas, fonts, dx, dy, dw, dh, "About Notepad");
            fonts.draw_text(canvas, dx + 18, dy + 42, "WinPad (Windows-style Notepad)", 14.0, 0x003399, false);
            fonts.draw_text(canvas, dx + 18, dy + 68, "Pure Rust + X11 + fontdue", 12.0, FG_TEXT, false);
            fonts.draw_text(canvas, dx + 18, dy + 88, "Ultra-lightweight RAM footprint (~3-8 MB)", 12.0, FG_MUTED, false);
            let h_ok = point_in(mouse_x, mouse_y, dx + dw - 92, dy + dh - 38, 76, 26);
            draw_button(canvas, fonts, dx + dw - 92, dy + dh - 38, 76, 26, "OK", h_ok);
        }
    }
}

fn draw_dialog_frame(canvas: &mut Canvas, fonts: &mut FontEngine, x: i32, y: i32, w: i32, h: i32, title: &str) {
    canvas.fill_rect(x + 3, y + 3, w, h, 0xCCCCCC);
    canvas.fill_rect(x, y, w, h, DIALOG_BG);
    canvas.fill_rect(x + 1, y + 1, w - 2, 26, DIALOG_HEADER_BG);
    canvas.fill_rect(x + 1, y + 27, w - 2, 1, SEPARATOR_COLOR);
    canvas.stroke_rect(x, y, w, h, DIALOG_BORDER);
    fonts.draw_text(canvas, x + 10, y + 6, title, 12.5, FG_TEXT, false);
}

#[inline]
pub fn point_in(px: i32, py: i32, x: i32, y: i32, w: i32, h: i32) -> bool {
    px >= x && px < x + w && py >= y && py < y + h
}
