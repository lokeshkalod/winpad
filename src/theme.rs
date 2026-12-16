//! Classic Windows 10/11 Notepad color palette and software 2D rasterizer.

pub const BG_EDITOR: u32 = 0xFFFFFF;
pub const FG_TEXT: u32 = 0x000000;
pub const FG_MUTED: u32 = 0x666666;
pub const BG_SELECTION: u32 = 0x0078D7;
pub const FG_SELECTION: u32 = 0xFFFFFF;
pub const CURSOR_COLOR: u32 = 0x000000;

pub const BG_MENUBAR: u32 = 0xFFFFFF;
pub const BORDER_MENUBAR: u32 = 0xE5E5E5;
pub const BG_MENU_HOVER: u32 = 0xE5F3FF;
pub const BORDER_MENU_HOVER: u32 = 0xCCE8FF;
pub const BG_DROPDOWN: u32 = 0xF2F2F2;
pub const BORDER_DROPDOWN: u32 = 0xCCCCCC;
pub const BG_DROPDOWN_HOVER: u32 = 0x90C8F6;
pub const SEPARATOR_COLOR: u32 = 0xD7D7D7;

pub const BG_STATUSBAR: u32 = 0xF0F0F0;
pub const BORDER_STATUSBAR: u32 = 0xD7D7D7;

pub const SCROLL_TRACK: u32 = 0xF0F0F0;
pub const SCROLL_THUMB: u32 = 0xCDCDCD;
pub const SCROLL_THUMB_HOVER: u32 = 0xA6A6A6;
pub const SCROLL_THUMB_DRAG: u32 = 0x606060;

pub const DIALOG_BG: u32 = 0xF0F0F0;
pub const DIALOG_HEADER_BG: u32 = 0xFFFFFF;
pub const DIALOG_BORDER: u32 = 0x999999;
pub const BTN_BG: u32 = 0xE1E1E1;
pub const BTN_BORDER: u32 = 0xADADAD;
pub const BTN_HOVER_BG: u32 = 0xE5F1FB;
pub const BTN_HOVER_BORDER: u32 = 0x0078D7;
pub const INPUT_BG: u32 = 0xFFFFFF;
pub const INPUT_BORDER: u32 = 0x7A7A7A;
pub const INPUT_FOCUS_BORDER: u32 = 0x0078D7;

pub const MENUBAR_H: i32 = 24;
pub const STATUSBAR_H: i32 = 22;
pub const SCROLLBAR_W: i32 = 17;

pub struct Canvas {
    pub width: usize,
    pub height: usize,
    /// Stored as 0x00RRGGBB (which in little-endian memory is [B, G, R, 0] for X11 ZPixmap 24-bit).
    pub pixels: Vec<u32>,
}

impl Canvas {
    pub fn new(width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            pixels: vec![BG_EDITOR; width * height],
        }
    }

    pub fn resize(&mut self, width: usize, height: usize) {
        if self.width == width && self.height == height {
            return;
        }
        self.width = width;
        self.height = height;
        self.pixels.resize(width * height, BG_EDITOR);
    }

    #[inline]
    pub fn as_bgra_bytes(&self) -> &[u8] {
        // Safety: u32 slice to u8 slice of length * 4 on little-endian targets
        // produces [B, G, R, 0] per pixel, matching X11 24/32-bit ZPixmap.
        unsafe {
            std::slice::from_raw_parts(self.pixels.as_ptr() as *const u8, self.pixels.len() * 4)
        }
    }

    pub fn fill_rect(&mut self, x: i32, y: i32, w: i32, h: i32, color: u32) {
        if w <= 0 || h <= 0 {
            return;
        }
        let x0 = x.max(0) as usize;
        let y0 = y.max(0) as usize;
        let x1 = (x + w).min(self.width as i32).max(0) as usize;
        let y1 = (y + h).min(self.height as i32).max(0) as usize;
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        for row in y0..y1 {
            let start = row * self.width + x0;
            let end = row * self.width + x1;
            self.pixels[start..end].fill(color);
        }
    }

    pub fn stroke_rect(&mut self, x: i32, y: i32, w: i32, h: i32, color: u32) {
        if w <= 0 || h <= 0 {
            return;
        }
        self.fill_rect(x, y, w, 1, color);
        self.fill_rect(x, y + h - 1, w, 1, color);
        self.fill_rect(x, y, 1, h, color);
        self.fill_rect(x + w - 1, y, 1, h, color);
    }

    #[inline]
    pub fn blend_pixel(&mut self, x: i32, y: i32, color: u32, alpha: u8) {
        if alpha == 0 || x < 0 || y < 0 {
            return;
        }
        let ux = x as usize;
        let uy = y as usize;
        if ux >= self.width || uy >= self.height {
            return;
        }
        let idx = uy * self.width + ux;
        if alpha == 255 {
            self.pixels[idx] = color;
            return;
        }
        let bg = self.pixels[idx];
        let a = alpha as u32;
        let inv = 255 - a;
        let r = (((color >> 16) & 0xFF) * a + ((bg >> 16) & 0xFF) * inv) / 255;
        let g = (((color >> 8) & 0xFF) * a + ((bg >> 8) & 0xFF) * inv) / 255;
        let b = ((color & 0xFF) * a + (bg & 0xFF) * inv) / 255;
        self.pixels[idx] = (r << 16) | (g << 8) | b;
    }
}
