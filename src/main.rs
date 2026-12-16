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
                        .get_property(true, win, ev.property, AtomEnum::ANY
