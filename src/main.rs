mod buffer;
mod font;
mod theme;
mod ui;

use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use x11rb::connection::Connection;
use x11rb::protocol::xproto::*;
use x11rb::protocol::Event;
use x11rb::wrapper::ConnectionExt as _;

use buffer::TextBuffer;
use font::FontEngine;
use theme::*;
use ui::*;

struct Atoms {
    wm_protocols: Atom,
    wm_delete_window: Atom,
    net_wm_name: Atom,
    utf8_string: Atom,
    clipboard: Atom,
    targets: Atom,
    winpad_clip: Atom,
}

struct App {
    buf: TextBuffer,
    file_path: Option<PathBuf>,
    cursor: usize,
    sel_anchor: Option<usize>,
    scroll_y: i32,
    scroll_x: i32,
    word_wrap: bool,
    status_bar: bool,
    font_size: f32,
    zoom_pct: u32,

    open_menu: Option<usize>,
    hover_menu: Option<usize>,
    hover_dropdown_item: Option<usize>,
    dialog: DialogKind,
    last_find: String,
    last_match_case: bool,

    mouse_x: i32,
    mouse_y: i32,
    dragging_text: bool,
    dragging_vscroll: bool,
    vscroll_drag_offset: i32,

    clipboard_text: String,
    should_exit: bool,
    title_dirty: bool,
}

impl App {
    fn new(initial_file: Option<PathBuf>) -> Self {
        let mut buf = TextBuffer::new();
        let mut file_path = None;
        if let Some(p) = initial_file {
            if let Ok(content) = fs::read_to_string(&p) {
                buf = TextBuffer::from_string(content);
                file_path = Some(p);
            } else {
                file_path = Some(p);
            }
        }
        Self {
            buf,
            file_path,
            cursor: 0,
            sel_anchor: None,
            scroll_y: 0,
            scroll_x: 0,
            word_wrap: false,
            status_bar: true,
            font_size: 14.0,
            zoom_pct: 100,
            open_menu: None,
            hover_menu: None,
            hover_dropdown_item: None,
            dialog: DialogKind::None,
            last_find: String::new(),
            last_match_case: false,
            mouse_x: 0,
            mouse_y: 0,
            dragging_text: false,
            dragging_vscroll: false,
            vscroll_drag_offset: 0,
            clipboard_text: String::new(),
            should_exit: false,
            title_dirty: true,
        }
    }

    fn window_title(&self) -> String {
        let name = self
            .file_path
            .as_ref()
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str())
            .unwrap_or("Untitled");
        if self.buf.dirty {
            format!("*{} - Notepad", name)
        } else {
            format!("{} - Notepad", name)
        }
    }

    fn selection_range(&self) -> Option<(usize, usize)> {
        let a = self.sel_anchor?;
        if a == self.cursor {
            None
        } else if a < self.cursor {
            Some((a, self.cursor))
        } else {
            Some((self.cursor, a))
        }
    }

    fn delete_selection(&mut self) -> bool {
        if let Some((s, e)) = self.selection_range() {
            self.buf.delete_range(s, e, true);
            self.cursor = s;
            self.sel_anchor = None;
            self.title_dirty = true;
            true
        } else {
            false
        }
    }

    fn insert_text_at_cursor(&mut self, text: &str) {
        self.delete_selection();
        self.buf.insert_str(self.cursor, text, true);
        self.cursor += text.len();
        self.title_dirty = true;
    }

    fn editor_rect(&self, cw: i32, ch: i32) -> (i32, i32, i32, i32) {
        let top = MENUBAR_H;
        let bottom = if self.status_bar { ch - STATUSBAR_H } else { ch };
        let w = (cw - SCROLLBAR_W).max(40);
        let h = (bottom - top).max(40);
        (0, top, w, h)
    }

    fn ensure_cursor_visible(&mut self, fonts: &mut FontEngine, cw: i32, ch: i32) {
        let (_, _, ew, eh) = self.editor_rect(cw, ch);
        let lh = fonts.line_height(self.font_size);
        let (line, col) = self.buf.pos_to_line_col(self.cursor);
        let char_w = fonts.char_advance('M', self.font_size, true).max(6.0);

        let cy = (line as i32) * lh + 6;
        if cy < self.scroll_y {
            self.scroll_y = (cy - 6).max(0);
        } else if cy + lh > self.scroll_y + eh {
            self.scroll_y = (cy + lh - eh + 6).max(0);
        }

        if !self.word_wrap {
            let cx = ((col as f32) * char_w) as i32 + 8;
            if cx < self.scroll_x {
                self.scroll_x = (cx - 16).max(0);
            } else if cx + 20 > self.scroll_x + ew {
                self.scroll_x = (cx - ew + 40).max(0);
            }
        } else {
            self.scroll_x = 0;
        }
    }
}

fn main() {
    let initial_file = std::env::args_os().nth(1).map(PathBuf::from);
    let mut app = App::new(initial_file);

    let (conn, screen_num) = x11rb::connect(None).expect("Failed to connect to X11 display");
    let screen = &conn.setup().roots[screen_num];
    let win = conn.generate_id().unwrap();
    let gc = conn.generate_id().unwrap();

    let atoms = Atoms {
        wm_protocols: conn.intern_atom(false, b"WM_PROTOCOLS").unwrap().reply().unwrap().atom,
        wm_delete_window: conn.intern_atom(false, b"WM_DELETE_WINDOW").unwrap().reply().unwrap().atom,
        net_wm_name: conn.intern_atom(false, b"_NET_WM_NAME").unwrap().reply().unwrap().atom,
        utf8_string: conn.intern_atom(false, b"UTF8_STRING").unwrap().reply().unwrap().atom,
        clipboard: conn.intern_atom(false, b"CLIPBOARD").unwrap().reply().unwrap().atom,
        targets: conn.intern_atom(false, b"TARGETS").unwrap().reply().unwrap().atom,
        winpad_clip: conn.intern_atom(false, b"WINPAD_CLIP").unwrap().reply().unwrap().atom,
    };

    let mut width: u16 = 860;
    let mut height: u16 = 580;

    let win_aux = CreateWindowAux::new()
        .background_pixel(screen.white_pixel)
        .event_mask(
            EventMask::EXPOSURE
                | EventMask::KEY_PRESS
                | EventMask::BUTTON_PRESS
                | EventMask::BUTTON_RELEASE
                | EventMask::POINTER_MOTION
                | EventMask::STRUCTURE_NOTIFY
                | EventMask::PROPERTY_CHANGE,
        );

    conn.create_window(
        x11rb::COPY_DEPTH_FROM_PARENT,
        win,
        screen.root,
        120,
        90,
        width,
        height,
        0,
        WindowClass::INPUT_OUTPUT,
        screen.root_visual,
        &win_aux,
    )
    .unwrap();

    conn.change_property32(
        PropMode::REPLACE,
        win,
        atoms.wm_protocols,
        AtomEnum::ATOM,
        &[atoms.wm_delete_window],
    )
    .unwrap();

    conn.create_gc(gc, win, &CreateGCAux::new()).unwrap();
    conn.map_window(win).unwrap();
    conn.flush().unwrap();

    let min_kc = conn.setup().min_keycode;
    let max_kc = conn.setup().max_keycode;
    let keymap = conn
        .get_keyboard_mapping(min_kc, max_kc - min_kc + 1)
        .unwrap()
        .reply()
        .unwrap();

    let mut fonts = FontEngine::new();
    let mut canvas = Canvas::new(width as usize, height as usize);
    let mut needs_redraw = true;

    loop {
        if app.title_dirty {
            let title = app.window_title();
            let _ = conn.change_property8(
                PropMode::REPLACE,
                win,
                AtomEnum::WM_NAME,
                AtomEnum::STRING,
                title.as_bytes(),
            );
            let _ = conn.change_property8(
                PropMode::REPLACE,
                win,
                atoms.net_wm_name,
                atoms.utf8_string,
                title.as_bytes(),
            );
            app.title_dirty = false;
        }

        if needs_redraw {
            render_app(&mut app, &mut fonts, &mut canvas);
            blit_canvas(&conn, win, gc, &canvas, screen.root_depth);
            conn.flush().unwrap();
            fonts.clear_cache_if_large();
            needs_redraw = false;
        }

        if app.should_exit {
            break;
        }

        let event = match conn.wait_for_event() {
            Ok(ev) => ev,
            Err(_) => break,
        };

        match event {
            Event::Expose(ev) => {
                if ev.count == 0 {
                    needs_redraw = true;
                }
            }
            Event::ConfigureNotify(ev) => {
                if ev.width != width || ev.height != height {
                    width = ev.width.max(200);
                    height = ev.height.max(150);
                    canvas.resize(width as usize, height as usize);
                    needs_redraw = true;
                }
            }
            Event::ClientMessage(ev) => {
                if ev.data.as_data32()[0] == atoms.wm_delete_window {
                    if app.buf.dirty {
                        app.dialog = DialogKind::ConfirmUnsaved {
                            pending: PendingAction::Exit,
                        };
                        needs_redraw = true;
                    } else {
                        break;
                    }
                }
            }
            Event::SelectionRequest(ev) => {
                handle_selection_request(&conn, &atoms, &ev, &app.clipboard_text);
            }
            Event::SelectionNotify(ev) => {
                if ev.property != x11rb::NONE {
                    if let Ok(reply) = conn
                        .get_property(true, win, ev.property, AtomEnum::ANY, 0, 1024 * 256)
                        .unwrap()
                        .reply()
                    {
                        if let Ok(text) = String::from_utf8(reply.value) {
                            let clean = text.replace("\r\n", "\n");
                            app.insert_text_at_cursor(&clean);
                            app.ensure_cursor_visible(&mut fonts, width as i32, height as i32);
                            needs_redraw = true;
                        }
                    }
                }
            }
            Event::MotionNotify(ev) => {
                app.mouse_x = ev.event_x as i32;
                app.mouse_y = ev.event_y as i32;
                let menu_rects = top_menu_rects(&mut fonts);
                if app.mouse_y < MENUBAR_H && app.dialog == DialogKind::None {
                    let prev = app.hover_menu;
                    app.hover_menu = hit_top_menu(&menu_rects, app.mouse_x);
                    if app.open_menu.is_some() && app.hover_menu.is_some() {
                        app.open_menu = app.hover_menu;
                    }
                    if prev != app.hover_menu {
                        needs_redraw = true;
                    }
                } else if app.hover_menu.is_some() {
                    app.hover_menu = None;
                    needs_redraw = true;
                }

                if let Some(m_idx) = app.open_menu {
                    let items = dropdown_items(m_idx, app.word_wrap, app.status_bar);
                    let new_hover = hit_dropdown_item(m_idx, &menu_rects, &items, app.mouse_x, app.mouse_y);
                    if new_hover != app.hover_dropdown_item {
                        app.hover_dropdown_item = new_hover;
                        needs_redraw = true;
                    }
                } else if app.dragging_vscroll {
                    let (_, ey, _, eh) = app.editor_rect(width as i32, height as i32);
                    let total_h = (app.buf.line_count() as i32) * fonts.line_height(app.font_size) + 12;
                    if total_h > eh {
                        let rel = (app.mouse_y - ey - app.vscroll_drag_offset).max(0);
                        let max_scroll = total_h - eh;
                        let thumb_h = ((eh * eh) / total_h).max(24).min(eh);
                        let track_usable = (eh - thumb_h).max(1);
                        app.scroll_y = ((rel as i64 * max_scroll as i64) / track_usable as i64)
                            .clamp(0, max_scroll as i64) as i32;
                        needs_redraw = true;
                    }
                } else if app.dragging_text && app.dialog == DialogKind::None {
                    let (mx, my) = (app.mouse_x, app.mouse_y);
                    let pos = hit_test_editor(&mut app, &mut fonts, mx, my, width as i32, height as i32);
                    if pos != app.cursor {
                        app.cursor = pos;
                        needs_redraw = true;
                    }
                }
            }
            Event::ButtonPress(ev) => {
                app.mouse_x = ev.event_x as i32;
                app.mouse_y = ev.event_y as i32;
                let cw = width as i32;
                let ch = height as i32;

                // Scroll wheel
                if ev.detail == 4 {
                    app.scroll_y = (app.scroll_y - fonts.line_height(app.font_size) * 3).max(0);
                    needs_redraw = true;
                    continue;
                } else if ev.detail == 5 {
                    let (_, _, _, eh) = app.editor_rect(cw, ch);
                    let total_h = (app.buf.line_count() as i32) * fonts.line_height(app.font_size) + 12;
                    let max_scroll = (total_h - eh).max(0);
                    app.scroll_y = (app.scroll_y + fonts.line_height(app.font_size) * 3).min(max_scroll);
                    needs_redraw = true;
                    continue;
                }

                if ev.detail != 1 {
                    continue;
                }

                if app.dialog != DialogKind::None {
                    handle_dialog_click(&mut app, &mut fonts, cw, ch);
                    needs_redraw = true;
                    continue;
                }

                let menu_rects = top_menu_rects(&mut fonts);
                if app.mouse_y < MENUBAR_H {
                    if let Some(idx) = hit_top_menu(&menu_rects, app.mouse_x) {
                        app.open_menu = if app.open_menu == Some(idx) { None } else { Some(idx) };
                        app.hover_dropdown_item = None;
                    } else {
                        app.open_menu = None;
                    }
                    needs_redraw = true;
                    continue;
                }

                if let Some(m_idx) = app.open_menu {
                    let items = dropdown_items(m_idx, app.word_wrap, app.status_bar);
                    if let Some(item_idx) = hit_dropdown_item(m_idx, &menu_rects, &items, app.mouse_x, app.mouse_y) {
                        if let Some(action) = items[item_idx].action {
                            app.open_menu = None;
                            execute_action(&mut app, &mut fonts, &conn, win, &atoms, action, cw, ch);
                            needs_redraw = true;
                            continue;
                        }
                    }
                    app.open_menu = None;
                    needs_redraw = true;
                    continue;
                }

                // Vertical scrollbar click
                let (ex, ey, ew, eh) = app.editor_rect(cw, ch);
                if app.mouse_x >= ex + ew && app.mouse_y >= ey && app.mouse_y < ey + eh {
                    app.dragging_vscroll = true;
                    app.vscroll_drag_offset = 12;
                    needs_redraw = true;
                    continue;
                }

                // Editor click
                let (mx, my) = (app.mouse_x, app.mouse_y);
                let pos = hit_test_editor(&mut app, &mut fonts, mx, my, cw, ch);
                let shift = ev.state.contains(KeyButMask::SHIFT);
                if shift {
                    if app.sel_anchor.is_none() {
                        app.sel_anchor = Some(app.cursor);
                    }
                } else {
                    app.sel_anchor = Some(pos);
                }
                app.cursor = pos;
                app.dragging_text = true;
                needs_redraw = true;
            }
            Event::ButtonRelease(ev) => {
                if ev.detail == 1 {
                    app.dragging_text = false;
                    app.dragging_vscroll = false;
                    if app.sel_anchor == Some(app.cursor) {
                        app.sel_anchor = None;
                    }
                }
            }
            Event::KeyPress(ev) => {
                let cw = width as i32;
                let ch = height as i32;
                let shift = ev.state.contains(KeyButMask::SHIFT);
                let ctrl = ev.state.contains(KeyButMask::CONTROL);
                let caps = ev.state.contains(KeyButMask::LOCK);
                let keysym = lookup_keysym(&keymap, min_kc, ev.detail, shift ^ caps);
                let keysym_unshifted = lookup_keysym(&keymap, min_kc, ev.detail, false);

                if app.dialog != DialogKind::None {
                    handle_dialog_key(&mut app, &mut fonts, keysym, keysym_unshifted, ctrl, cw, ch);
                    needs_redraw = true;
                    continue;
                }

                if app.open_menu.is_some() && keysym == 0xFF1B {
                    app.open_menu = None;
                    needs_redraw = true;
                    continue;
                }

                handle_editor_key(
                    &mut app,
                    &mut fonts,
                    &conn,
                    win,
                    &atoms,
                    keysym,
                    keysym_unshifted,
                    shift,
                    ctrl,
                    cw,
                    ch,
                );
                needs_redraw = true;
            }
            _ => {}
        }
    }
}

fn lookup_keysym(keymap: &GetKeyboardMappingReply, min_kc: u8, keycode: u8, shifted: bool) -> u32 {
    if keycode < min_kc {
        return 0;
    }
    let idx = (keycode - min_kc) as usize * keymap.keysyms_per_keycode as usize;
    if idx >= keymap.keysyms.len() {
        return 0;
    }
    let col = if shifted && keymap.keysyms_per_keycode > 1 { 1 } else { 0 };
    let sym = keymap.keysyms.get(idx + col).copied().unwrap_or(0);
    if sym == 0 && col == 1 {
        keymap.keysyms[idx]
    } else {
        sym
    }
}

fn keysym_to_char(sym: u32) -> Option<char> {
    if (0x0020..=0x007E).contains(&sym) {
        char::from_u32(sym)
    } else if (0x00A0..=0x00FF).contains(&sym) {
        char::from_u32(sym)
    } else if (0x01000000..=0x0110FFFF).contains(&sym) {
        char::from_u32(sym - 0x01000000)
    } else {
        None
    }
}

fn handle_editor_key(
    app: &mut App,
    fonts: &mut FontEngine,
    conn: &impl Connection,
    win: Window,
    atoms: &Atoms,
    sym: u32,
    sym_low: u32,
    shift: bool,
    ctrl: bool,
    cw: i32,
    ch: i32,
) {
    if ctrl && sym_low <= 0x7F {
        match sym_low as u8 {
            b'n' | b'N' => {
                let act = if shift { MenuAction::NewWindow } else { MenuAction::New };
                execute_action(app, fonts, conn, win, atoms, act, cw, ch);
                return;
            }
            b'o' | b'O' => { execute_action(app, fonts, conn, win, atoms, MenuAction::Open, cw, ch); return; }
            b's' | b'S' => {
                let act = if shift { MenuAction::SaveAs } else { MenuAction::Save };
                execute_action(app, fonts, conn, win, atoms, act, cw, ch);
                return;
            }
            b'q' | b'Q' => { execute_action(app, fonts, conn, win, atoms, MenuAction::Exit, cw, ch); return; }
            b'z' | b'Z' => { execute_action(app, fonts, conn, win, atoms, MenuAction::Undo, cw, ch); return; }
            b'x' | b'X' => { execute_action(app, fonts, conn, win, atoms, MenuAction::Cut, cw, ch); return; }
            b'c' | b'C' => { execute_action(app, fonts, conn, win, atoms, MenuAction::Copy, cw, ch); return; }
            b'v' | b'V' => { execute_action(app, fonts, conn, win, atoms, MenuAction::Paste, cw, ch); return; }
            b'a' | b'A' => { execute_action(app, fonts, conn, win, atoms, MenuAction::SelectAll, cw, ch); return; }
            b'f' | b'F' => { execute_action(app, fonts, conn, win, atoms, MenuAction::Find, cw, ch); return; }
            b'h' | b'H' => { execute_action(app, fonts, conn, win, atoms, MenuAction::Replace, cw, ch); return; }
            b'g' | b'G' => { execute_action(app, fonts, conn, win, atoms, MenuAction::GoTo, cw, ch); return; }
            0x2B | 0x3D => { execute_action(app, fonts, conn, win, atoms, MenuAction::ZoomIn, cw, ch); return; }
            0x2D => { execute_action(app, fonts, conn, win, atoms, MenuAction::ZoomOut, cw, ch); return; }
            0x30 => { execute_action(app, fonts, conn, win, atoms, MenuAction::ZoomReset, cw, ch); return; }
            _ => {}
        }
    }

    match sym {
        0xFFC0 => { // F3
            execute_action(app, fonts, conn, win, atoms, MenuAction::FindNext, cw, ch);
        }
        0xFFC2 => { // F5
            execute_action(app, fonts, conn, win, atoms, MenuAction::TimeDate, cw, ch);
        }
        0xFF0D | 0xFF8D => { // Return / KP_Enter
            app.insert_text_at_cursor("\n");
        }
        0xFF09 => { // Tab
            app.insert_text_at_cursor("\t");
        }
        0xFF08 => { // BackSpace
            if !app.delete_selection() && app.cursor > 0 {
                let prev = app.buf.prev_char_boundary(app.cursor);
                app.buf.delete_range(prev, app.cursor, true);
                app.cursor = prev;
                app.title_dirty = true;
            }
        }
        0xFFFF => { // Delete
            if !app.delete_selection() && app.cursor < app.buf.len() {
                let next = app.buf.next_char_boundary(app.cursor);
                app.buf.delete_range(app.cursor, next, true);
                app.title_dirty = true;
            }
        }
        0xFF51 => { // Left
            update_selection_before_move(app, shift);
            app.cursor = app.buf.prev_char_boundary(app.cursor);
            clear_selection_if_unshifted(app, shift);
        }
        0xFF53 => { // Right
            update_selection_before_move(app, shift);
            app.cursor = app.buf.next_char_boundary(app.cursor);
            clear_selection_if_unshifted(app, shift);
        }
        0xFF52 => { // Up
            update_selection_before_move(app, shift);
            let (line, col) = app.buf.pos_to_line_col(app.cursor);
            if line > 0 {
                app.cursor = app.buf.line_col_to_pos(line - 1, col);
            }
            clear_selection_if_unshifted(app, shift);
        }
        0xFF54 => { // Down
            update_selection_before_move(app, shift);
            let (line, col) = app.buf.pos_to_line_col(app.cursor);
            let total = app.buf.line_count();
            if line + 1 < total {
                app.cursor = app.buf.line_col_to_pos(line + 1, col);
            }
            clear_selection_if_unshifted(app, shift);
        }
        0xFF50 => { // Home
            update_selection_before_move(app, shift);
            let (line, _) = app.buf.pos_to_line_col(app.cursor);
            let (start, _) = app.buf.line_range(line);
            app.cursor = start;
            clear_selection_if_unshifted(app, shift);
        }
        0xFF57 => { // End
            update_selection_before_move(app, shift);
            let (line, _) = app.buf.pos_to_line_col(app.cursor);
            let (_, end) = app.buf.line_range(line);
            app.cursor = end;
            clear_selection_if_unshifted(app, shift);
        }
        0xFF55 => { // Page_Up
            update_selection_before_move(app, shift);
            let (line, col) = app.buf.pos_to_line_col(app.cursor);
            let (_, _, _, eh) = app.editor_rect(cw, ch);
            let page_lines = (eh / fonts.line_height(app.font_size)).max(1) as usize;
            app.cursor = app.buf.line_col_to_pos(line.saturating_sub(page_lines), col);
            clear_selection_if_unshifted(app, shift);
        }
        0xFF56 => { // Page_Down
            update_selection_before_move(app, shift);
            let (line, col) = app.buf.pos_to_line_col(app.cursor);
            let (_, _, _, eh) = app.editor_rect(cw, ch);
            let page_lines = (eh / fonts.line_height(app.font_size)).max(1) as usize;
            let total = app.buf.line_count();
            app.cursor = app.buf.line_col_to_pos((line + page_lines).min(total.saturating_sub(1)), col);
            clear_selection_if_unshifted(app, shift);
        }
        _ => {
            if let Some(ch_in) = keysym_to_char(sym) {
                let mut tmp = [0u8; 4];
                let s = ch_in.encode_utf8(&mut tmp);
                app.insert_text_at_cursor(s);
            }
        }
    }
    app.ensure_cursor_visible(fonts, cw, ch);
}

fn update_selection_before_move(app: &mut App, shift: bool) {
    if shift && app.sel_anchor.is_none() {
        app.sel_anchor = Some(app.cursor);
    }
}

fn clear_selection_if_unshifted(app: &mut App, shift: bool) {
    if !shift {
        app.sel_anchor = None;
    } else if app.sel_anchor == Some(app.cursor) {
        app.sel_anchor = None;
    }
}

fn execute_action(
    app: &mut App,
    fonts: &mut FontEngine,
    conn: &impl Connection,
    win: Window,
    atoms: &Atoms,
    action: MenuAction,
    cw: i32,
    ch: i32,
) {
    match action {
        MenuAction::New => {
            if app.buf.dirty {
                app.dialog = DialogKind::ConfirmUnsaved { pending: PendingAction::New };
            } else {
                reset_document(app);
            }
        }
        MenuAction::NewWindow => {
            if let Ok(exe) = std::env::current_exe() {
                let _ = Command::new(exe).spawn();
            }
        }
        MenuAction::Open => {
            if app.buf.dirty {
                app.dialog = DialogKind::ConfirmUnsaved { pending: PendingAction::Open };
            } else {
                app.dialog = DialogKind::open_file_picker(false, app.file_path.as_ref());
            }
        }
        MenuAction::Save => {
            if let Some(p) = app.file_path.clone() {
                if fs::write(&p, app.buf.to_save_string()).is_ok() {
                    app.buf.dirty = false;
                    app.title_dirty = true;
                }
            } else {
                app.dialog = DialogKind::open_file_picker(true, None);
            }
        }
        MenuAction::SaveAs => {
            app.dialog = DialogKind::open_file_picker(true, app.file_path.as_ref());
        }
        MenuAction::Exit => {
            if app.buf.dirty {
                app.dialog = DialogKind::ConfirmUnsaved { pending: PendingAction::Exit };
            } else {
                app.should_exit = true;
            }
        }
        MenuAction::Undo => {
            if let Some(pos) = app.buf.undo() {
                app.cursor = pos;
                app.sel_anchor = None;
                app.title_dirty = true;
                app.ensure_cursor_visible(fonts, cw, ch);
            }
        }
        MenuAction::Cut => {
            if let Some((s, e)) = app.selection_range() {
                app.clipboard_text = app.buf.slice_string(s, e);
                let _ = conn.set_selection_owner(win, atoms.clipboard, x11rb::CURRENT_TIME);
                app.delete_selection();
                app.ensure_cursor_visible(fonts, cw, ch);
            }
        }
        MenuAction::Copy => {
            if let Some((s, e)) = app.selection_range() {
                app.clipboard_text = app.buf.slice_string(s, e);
                let _ = conn.set_selection_owner(win, atoms.clipboard, x11rb::CURRENT_TIME);
            }
        }
        MenuAction::Paste => {
            let _ = conn.convert_selection(
                win,
                atoms.clipboard,
                atoms.utf8_string,
                atoms.winpad_clip,
                x11rb::CURRENT_TIME,
            );
        }
        MenuAction::Delete => {
            app.delete_selection();
            app.ensure_cursor_visible(fonts, cw, ch);
        }
        MenuAction::Find => {
            app.dialog = DialogKind::Find {
                query: app.last_find.clone(),
                match_case: app.last_match_case,
                not_found: false,
            };
        }
        MenuAction::FindNext => {
            if !app.last_find.is_empty() {
                if let Some((s, e)) = app.buf.find_next(&app.last_find, app.cursor, app.last_match_case) {
                    app.sel_anchor = Some(s);
                    app.cursor = e;
                    app.ensure_cursor_visible(fonts, cw, ch);
                }
            }
        }
        MenuAction::Replace => {
            app.dialog = DialogKind::Replace {
                query: app.last_find.clone(),
                replacement: String::new(),
                match_case: app.last_match_case,
                active_field: 0,
                status: String::new(),
            };
        }
        MenuAction::GoTo => {
            let (line, _) = app.buf.pos_to_line_col(app.cursor);
            app.dialog = DialogKind::GoTo {
                line_input: (line + 1).to_string(),
            };
        }
        MenuAction::SelectAll => {
            app.sel_anchor = Some(0);
            app.cursor = app.buf.len();
        }
        MenuAction::TimeDate => {
            let td = format_utc_datetime();
            app.insert_text_at_cursor(&td);
            app.ensure_cursor_visible(fonts, cw, ch);
        }
        MenuAction::ToggleWordWrap => {
            app.word_wrap = !app.word_wrap;
            app.scroll_x = 0;
        }
        MenuAction::ZoomIn => {
            if app.zoom_pct < 300 {
                app.zoom_pct += 10;
                app.font_size = 14.0 * (app.zoom_pct as f32 / 100.0);
            }
        }
        MenuAction::ZoomOut => {
            if app.zoom_pct > 50 {
                app.zoom_pct -= 10;
                app.font_size = 14.0 * (app.zoom_pct as f32 / 100.0);
            }
        }
        MenuAction::ZoomReset => {
            app.zoom_pct = 100;
            app.font_size = 14.0;
        }
        MenuAction::ToggleStatusBar => {
            app.status_bar = !app.status_bar;
        }
        MenuAction::About => {
            app.dialog = DialogKind::About;
        }
    }
}

fn reset_document(app: &mut App) {
    app.buf = TextBuffer::new();
    app.file_path = None;
    app.cursor = 0;
    app.sel_anchor = None;
    app.scroll_y = 0;
    app.scroll_x = 0;
    app.title_dirty = true;
}

fn handle_selection_request(
    conn: &impl Connection,
    atoms: &Atoms,
    ev: &SelectionRequestEvent,
    clip: &str,
) {
    let mut notify_prop = ev.property;
    if ev.target == atoms.targets {
        let supported = [atoms.targets, atoms.utf8_string, AtomEnum::STRING.into()];
        let _ = conn.change_property32(
            PropMode::REPLACE,
            ev.requestor,
            ev.property,
            AtomEnum::ATOM,
            &supported,
        );
    } else if ev.target == atoms.utf8_string || ev.target == AtomEnum::STRING.into() {
        let _ = conn.change_property8(
            PropMode::REPLACE,
            ev.requestor,
            ev.property,
            ev.target,
            clip.as_bytes(),
        );
    } else {
        notify_prop = x11rb::NONE;
    }

    let reply = SelectionNotifyEvent {
        response_type: SELECTION_NOTIFY_EVENT,
        sequence: 0,
        time: ev.time,
        requestor: ev.requestor,
        selection: ev.selection,
        target: ev.target,
        property: notify_prop,
    };
    let _ = conn.send_event(false, ev.requestor, EventMask::NO_EVENT, reply);
    let _ = conn.flush();
}

fn handle_dialog_key(
    app: &mut App,
    fonts: &mut FontEngine,
    sym: u32,
    _sym_low: u32,
    _ctrl: bool,
    cw: i32,
    ch: i32,
) {
    if sym == 0xFF1B {
        app.dialog = DialogKind::None;
        return;
    }

    let mut close_dialog = false;
    let mut jump_to_cursor = false;
    let mut dialog = std::mem::replace(&mut app.dialog, DialogKind::None);

    match &mut dialog {
        DialogKind::Find { query, not_found, match_case } => {
            if sym == 0xFF08 {
                query.pop();
                *not_found = false;
            } else if sym == 0xFF0D || sym == 0xFF8D {
                app.last_find = query.clone();
                app.last_match_case = *match_case;
                if let Some((s, e)) = app.buf.find_next(query, app.cursor, *match_case) {
                    app.sel_anchor = Some(s);
                    app.cursor = e;
                    *not_found = false;
                    jump_to_cursor = true;
                } else {
                    *not_found = true;
                }
            } else if let Some(c) = keysym_to_char(sym) {
                query.push(c);
                *not_found = false;
            }
        }
        DialogKind::Replace { query, replacement, active_field, status, .. } => {
            if sym == 0xFF09 {
                *active_field = 1 - *active_field;
            } else if sym == 0xFF08 {
                let target = if *active_field == 0 { query } else { replacement };
                target.pop();
                status.clear();
            } else if let Some(c) = keysym_to_char(sym) {
                let target = if *active_field == 0 { query } else { replacement };
                target.push(c);
                status.clear();
            }
        }
        DialogKind::GoTo { line_input } => {
            if sym == 0xFF08 {
                line_input.pop();
            } else if sym == 0xFF0D || sym == 0xFF8D {
                if let Ok(num) = line_input.trim().parse::<usize>() {
                    let target = num.saturating_sub(1);
                    app.cursor = app.buf.line_col_to_pos(target, 0);
                    app.sel_anchor = None;
                    jump_to_cursor = true;
                    close_dialog = true;
                }
            } else if let Some(c) = keysym_to_char(sym) {
                if c.is_ascii_digit() {
                    line_input.push(c);
                }
            }
        }
        DialogKind::FilePicker { is_save, dir, filename, error, .. } => {
            if sym == 0xFF08 {
                filename.pop();
                error.clear();
            } else if sym == 0xFF0D || sym == 0xFF8D {
                let target = dir.join(filename.trim());
                if *is_save {
                    if fs::write(&target, app.buf.to_save_string()).is_ok() {
                        app.file_path = Some(target);
                        app.buf.dirty = false;
                        app.title_dirty = true;
                        close_dialog = true;
                    } else {
                        *error = "Cannot write file".to_string();
                    }
                } else if let Ok(content) = fs::read_to_string(&target) {
                    app.buf = TextBuffer::from_string(content);
                    app.file_path = Some(target);
                    app.cursor = 0;
                    app.sel_anchor = None;
                    app.scroll_y = 0;
                    app.scroll_x = 0;
                    app.title_dirty = true;
                    close_dialog = true;
                } else {
                    *error = "Cannot open file".to_string();
                }
            } else if let Some(c) = keysym_to_char(sym) {
                filename.push(c);
                error.clear();
            }
        }
        DialogKind::About | DialogKind::ConfirmUnsaved { .. } => {
            if sym == 0xFF0D || sym == 0xFF8D {
                close_dialog = true;
            }
        }
        DialogKind::None => {}
    }

    if !close_dialog {
        app.dialog = dialog;
    }
    if jump_to_cursor {
        app.ensure_cursor_visible(fonts, cw, ch);
    }
}

fn handle_dialog_click(app: &mut App, fonts: &mut FontEngine, cw: i32, ch: i32) {
    let mx = app.mouse_x;
    let my = app.mouse_y;
    let mut next_dialog: Option<DialogKind> = None;
    let mut jump_to_cursor = false;
    let mut dialog = std::mem::replace(&mut app.dialog, DialogKind::None);

    match &mut dialog {
        DialogKind::Find { query, match_case, not_found } => {
            let dx = (cw - 380) / 2;
            let dy = 60;
            if point_in(mx, my, dx + 14, dy + 80, 100, 16) {
                *match_case = !*match_case;
            } else if point_in(mx, my, dx + 290, dy + 37, 76, 25) {
                app.last_find = query.clone();
                app.last_match_case = *match_case;
                if let Some((s, e)) = app.buf.find_next(query, app.cursor, *match_case) {
                    app.sel_anchor = Some(s);
                    app.cursor = e;
                    *not_found = false;
                    jump_to_cursor = true;
                } else {
                    *not_found = true;
                }
            } else if point_in(mx, my, dx + 290, dy + 70, 76, 25) {
                next_dialog = Some(DialogKind::None);
            }
        }
        DialogKind::Replace { query, replacement, match_case, active_field, status } => {
            let dx = (cw - 400) / 2;
            let dy = 60;
            if point_in(mx, my, dx + 100, dy + 38, 195, 24) {
                *active_field = 0;
            } else if point_in(mx, my, dx + 100, dy + 70, 195, 24) {
                *active_field = 1;
            } else if point_in(mx, my, dx + 14, dy + 114, 100, 16) {
                *match_case = !*match_case;
            } else if point_in(mx, my, dx + 305, dy + 37, 82, 24) {
                app.last_find = query.clone();
                app.last_match_case = *match_case;
                if let Some((s, e)) = app.buf.find_next(query, app.cursor, *match_case) {
                    app.sel_anchor = Some(s);
                    app.cursor = e;
                    status.clear();
                    jump_to_cursor = true;
                } else {
                    *status = "Not found".to_string();
                }
            } else if point_in(mx, my, dx + 305, dy + 66, 82, 24) {
                if let Some((s, e)) = app.selection_range() {
                    app.buf.delete_range(s, e, true);
                    app.buf.insert_str(s, replacement, true);
                    app.cursor = s + replacement.len();
                    app.sel_anchor = None;
                    app.title_dirty = true;
                }
                if let Some((s, e)) = app.buf.find_next(query, app.cursor, *match_case) {
                    app.sel_anchor = Some(s);
                    app.cursor = e;
                    jump_to_cursor = true;
                }
            } else if point_in(mx, my, dx + 305, dy + 95, 82, 24) {
                if !query.is_empty() {
                    let full = app.buf.slice_string(0, app.buf.len());
                    let replaced = if *match_case {
                        full.replace(query.as_str(), replacement.as_str())
                    } else {
                        // Simple case-insensitive replace
                        let mut out = String::with_capacity(full.len());
                        let mut pos = 0;
                        let q_l = query.to_lowercase();
                        while let Some((s, e)) = app.buf.find_next(&q_l, pos, false) {
                            if s < pos { break; }
                            out.push_str(&full[pos..s]);
                            out.push_str(replacement);
                            pos = e;
                        }
                        out.push_str(&full[pos..]);
                        out
                    };
                    let len = app.buf.len();
                    app.buf.delete_range(0, len, true);
                    app.buf.insert_str(0, &replaced, true);
                    app.cursor = 0;
                    app.sel_anchor = None;
                    app.title_dirty = true;
                    *status = "Replaced all".to_string();
                }
            } else if point_in(mx, my, dx + 305, dy + 124, 82, 24) {
                next_dialog = Some(DialogKind::None);
            }
        }
        DialogKind::GoTo { line_input } => {
            let dx = (cw - 260) / 2;
            let dy = (ch - 122) / 2;
            if point_in(mx, my, dx + 82, dy + 90, 76, 24) {
                if let Ok(num) = line_input.trim().parse::<usize>() {
                    app.cursor = app.buf.line_col_to_pos(num.saturating_sub(1), 0);
                    app.sel_anchor = None;
                    jump_to_cursor = true;
                    next_dialog = Some(DialogKind::None);
                }
            } else if point_in(mx, my, dx + 170, dy + 90, 76, 24) {
                next_dialog = Some(DialogKind::None);
            }
        }
        DialogKind::FilePicker { is_save, dir, entries, selected, filename, scroll, error } => {
            let dw = 480.min(cw - 40);
            let dh = 360.min(ch - 40);
            let dx = (cw - dw) / 2;
            let dy = (ch - dh) / 2;
            let lx = dx + 14;
            let ly = dy + 54;
            let lw = dw - 28;
            let lh = dh - 134;

            if point_in(mx, my, lx, ly, lw, lh) {
                let row = ((my - ly - 2) / 20).max(0) as usize + *scroll;
                if let Some((name, is_dir)) = entries.get(row).cloned() {
                    if is_dir {
                        let new_dir = if name == ".." {
                            dir.parent().map(|p| p.to_path_buf()).unwrap_or_else(|| dir.clone())
                        } else {
                            dir.join(&name)
                        };
                        *dir = new_dir;
                        *entries = read_dir_entries(dir);
                        *selected = None;
                        *scroll = 0;
                    } else {
                        *selected = Some(row);
                        *filename = name;
                    }
                }
            } else if point_in(mx, my, dx + dw - 178, dy + dh - 36, 76, 24) {
                let target = dir.join(filename.trim());
                if *is_save {
                    if fs::write(&target, app.buf.to_save_string()).is_ok() {
                        app.file_path = Some(target);
                        app.buf.dirty = false;
                        app.title_dirty = true;
                        next_dialog = Some(DialogKind::None);
                    } else {
                        *error = "Cannot write file".to_string();
                    }
                } else if let Ok(content) = fs::read_to_string(&target) {
                    app.buf = TextBuffer::from_string(content);
                    app.file_path = Some(target);
                    app.cursor = 0;
                    app.sel_anchor = None;
                    app.scroll_y = 0;
                    app.scroll_x = 0;
                    app.title_dirty = true;
                    next_dialog = Some(DialogKind::None);
                } else {
                    *error = "Cannot open file".to_string();
                }
            } else if point_in(mx, my, dx + dw - 90, dy + dh - 36, 76, 24) {
                next_dialog = Some(DialogKind::None);
            }
        }
        DialogKind::ConfirmUnsaved { pending } => {
            let p = *pending;
            let dx = (cw - 360) / 2;
            let dy = (ch - 128) / 2;
            if point_in(mx, my, dx + 80, dy + 88, 82, 26) {
                if let Some(path) = app.file_path.clone() {
                    let _ = fs::write(path, app.buf.to_save_string());
                    app.buf.dirty = false;
                    match p {
                        PendingAction::New => { reset_document(app); next_dialog = Some(DialogKind::None); }
                        PendingAction::Open => { next_dialog = Some(DialogKind::open_file_picker(false, app.file_path.as_ref())); }
                        PendingAction::Exit => { app.should_exit = true; next_dialog = Some(DialogKind::None); }
                    }
                } else {
                    next_dialog = Some(DialogKind::open_file_picker(true, None));
                }
            } else if point_in(mx, my, dx + 170, dy + 88, 92, 26) {
                match p {
                    PendingAction::New => { reset_document(app); next_dialog = Some(DialogKind::None); }
                    PendingAction::Open => { next_dialog = Some(DialogKind::open_file_picker(false, app.file_path.as_ref())); }
                    PendingAction::Exit => { app.should_exit = true; next_dialog = Some(DialogKind::None); }
                }
            } else if point_in(mx, my, dx + 270, dy + 88, 76, 26) {
                next_dialog = Some(DialogKind::None);
            }
        }
        DialogKind::About => {
            let dx = (cw - 340) / 2;
            let dy = (ch - 170) / 2;
            if point_in(mx, my, dx + 340 - 92, dy + 170 - 38, 76, 26) {
                next_dialog = Some(DialogKind::None);
            }
        }
        DialogKind::None => {}
    }

    app.dialog = next_dialog.unwrap_or(dialog);
    if jump_to_cursor {
        app.ensure_cursor_visible(fonts, cw, ch);
    }
}

fn hit_top_menu(rects: &[(i32, i32)], mx: i32) -> Option<usize> {
    rects.iter().position(|&(x, w)| mx >= x && mx < x + w)
}

fn hit_dropdown_item(
    menu_idx: usize,
    rects: &[(i32, i32)],
    items: &[MenuItem],
    mx: i32,
    my: i32,
) -> Option<usize> {
    let (dx, dy, dw, dh) = dropdown_bounds(menu_idx, rects, items);
    if !point_in(mx, my, dx, dy, dw, dh) {
        return None;
    }
    let mut cy = dy + 3;
    for (i, it) in items.iter().enumerate() {
        let item_h = if it.label == "---" { 9 } else { 24 };
        if my >= cy && my < cy + item_h && it.action.is_some() {
            return Some(i);
        }
        cy += item_h;
    }
    None
}

fn hit_test_editor(
    app: &mut App,
    fonts: &mut FontEngine,
    mx: i32,
    my: i32,
    cw: i32,
    ch: i32,
) -> usize {
    let (ex, ey, _, _) = app.editor_rect(cw, ch);
    let lh = fonts.line_height(app.font_size);
    let total_lines = app.buf.line_count();
    let rel_y = (my - ey + app.scroll_y - 6).max(0);
    let line = ((rel_y / lh) as usize).min(total_lines.saturating_sub(1));
    let (start, end) = app.buf.line_range(line);
    let line_str = app.buf.slice_string(start, end);

    let target_x = (mx - ex - 8 + app.scroll_x).max(0) as f32;
    let mut pen = 0.0f32;
    let mut byte_off = 0;
    for ch_val in line_str.chars() {
        let adv = fonts.char_advance(ch_val, app.font_size, true);
        if pen + adv * 0.5 >= target_x {
            break;
        }
        pen += adv;
        byte_off += ch_val.len_utf8();
    }
    start + byte_off
}

fn render_app(app: &mut App, fonts: &mut FontEngine, canvas: &mut Canvas) {
    let cw = canvas.width as i32;
    let ch = canvas.height as i32;
    canvas.fill_rect(0, 0, cw, ch, BG_EDITOR);

    let (ex, ey, ew, eh) = app.editor_rect(cw, ch);
    let lh = fonts.line_height(app.font_size);
    let total_lines = app.buf.line_count();
    let sel = app.selection_range();

    let first_line = (app.scroll_y / lh).max(0) as usize;
    let visible_lines = ((eh / lh) + 2) as usize;
    let last_line = (first_line + visible_lines).min(total_lines);

    for line_idx in first_line..last_line {
        let ly = ey + 6 + (line_idx as i32) * lh - app.scroll_y;
        if ly + lh < ey || ly >= ey + eh {
            continue;
        }
        let (start, end) = app.buf.line_range(line_idx);
        let line_str = app.buf.slice_string(start, end);

        let mut pen_x = (ex + 8 - app.scroll_x) as f32;
        let mut byte_pos = start;

        for ch_val in line_str.chars() {
            let adv = fonts.char_advance(ch_val, app.font_size, true);
            let char_end = byte_pos + ch_val.len_utf8();

            if app.word_wrap && pen_x + adv > (ex + ew - 8) as f32 {
                // Simple wrap visual indicator at right margin
                break;
            }

            let in_sel = sel.map(|(s, e)| byte_pos >= s && byte_pos < e).unwrap_or(false);
            let ix = pen_x.round() as i32;
            let iw = adv.ceil() as i32;

            if ix + iw >= ex && ix < ex + ew {
                if in_sel {
                    canvas.fill_rect(ix, ly, iw.max(1), lh, BG_SELECTION);
                }
                if ch_val != '\t' {
                    let mut tmp = [0u8; 4];
                    let s = ch_val.encode_utf8(&mut tmp);
                    let color = if in_sel { FG_SELECTION } else { FG_TEXT };
                    fonts.draw_text(canvas, ix, ly, s, app.font_size, color, true);
                }
            }

            if byte_pos == app.cursor && app.dialog == DialogKind::None {
                canvas.fill_rect(ix, ly + 1, 1, lh - 2, CURSOR_COLOR);
            }

            pen_x += adv;
            byte_pos = char_end;
        }

        if app.cursor == end && app.dialog == DialogKind::None {
            let ix = pen_x.round() as i32;
            if ix >= ex && ix < ex + ew {
                canvas.fill_rect(ix, ly + 1, 1, lh - 2, CURSOR_COLOR);
            }
        }
    }

    // Vertical Scrollbar
    let sx = ex + ew;
    canvas.fill_rect(sx, ey, SCROLLBAR_W, eh, SCROLL_TRACK);
    let total_h = (total_lines as i32) * lh + 12;
    if total_h > eh {
        let thumb_h = ((eh * eh) / total_h).max(24).min(eh);
        let max_scroll = (total_h - eh).max(1);
        let thumb_y = ey + ((app.scroll_y as i64 * (eh - thumb_h) as i64) / max_scroll as i64) as i32;
        let thumb_color = if app.dragging_vscroll {
            SCROLL_THUMB_DRAG
        } else if point_in(app.mouse_x, app.mouse_y, sx, thumb_y, SCROLLBAR_W, thumb_h) {
            SCROLL_THUMB_HOVER
        } else {
            SCROLL_THUMB
        };
        canvas.fill_rect(sx + 2, thumb_y, SCROLLBAR_W - 4, thumb_h, thumb_color);
    }

    // Status Bar
    if app.status_bar {
        let (line, col) = app.buf.pos_to_line_col(app.cursor);
        draw_statusbar(canvas, fonts, line, col, app.zoom_pct, app.buf.line_ending.label());
    }

    // Menu Bar
    let menu_rects = top_menu_rects(fonts);
    draw_menubar(canvas, fonts, &menu_rects, app.hover_menu, app.open_menu);

    // Active Dropdown
    if let Some(m_idx) = app.open_menu {
        let items = dropdown_items(m_idx, app.word_wrap, app.status_bar);
        draw_dropdown(canvas, fonts, m_idx, &menu_rects, &items, app.hover_dropdown_item);
    }

    // Modal Dialog
    if app.dialog != DialogKind::None {
        draw_dialog(canvas, fonts, &app.dialog, app.mouse_x, app.mouse_y);
    }
}

fn blit_canvas(conn: &impl Connection, win: Window, gc: Gcontext, canvas: &Canvas, depth: u8) {
    let w = canvas.width as u16;
    let h = canvas.height as u16;
    let bytes = canvas.as_bgra_bytes();
    let row_bytes = canvas.width * 4;
    let strip_h: usize = 64;

    let mut y = 0usize;
    while y < h as usize {
        let chunk_h = strip_h.min(h as usize - y);
        let start = y * row_bytes;
        let end = (y + chunk_h) * row_bytes;
        let _ = conn.put_image(
            ImageFormat::Z_PIXMAP,
            win,
            gc,
            w,
            chunk_h as u16,
            0,
            y as i16,
            0,
            depth,
            &bytes[start..end],
        );
        y += chunk_h;
    }
}

/// Pure-Rust UTC timestamp formatter for F5 (Time/Date), avoiding libc/chrono dependencies.
fn format_utc_datetime() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let days = (secs / 86400) as i64;
    let rem = secs % 86400;
    let hour = rem / 3600;
    let min = (rem % 3600) / 60;

    // Howard Hinnant's civil_from_days
    let z = days + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };

    format!("{:02}:{:02} {:02}/{:02}/{:04} UTC", hour, min, d, m, year)
}
