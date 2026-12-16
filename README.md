# WinPad (Pure Rust Windows Notepad for Linux)

An ultra-lightweight, pure-Rust clone of classic Windows Notepad for Linux (X11 / XWayland), engineered for minimal RAM consumption (~3–8 MB RSS) and fast startup.

## Why It Uses So Little RAM
- **Zero heavy toolkits**: No Electron, Chromium, GTK, Qt, or OpenGL context. Talks directly to X11 via `x11rb` (pure Rust).
- **Single software framebuffer**: Allocates only `width * height * 4` bytes (~1.8 MB at 800×600).
- **Compact glyph cache**: Rasterizes glyphs on demand with `fontdue` (pure Rust) and caches only 8-bit alpha coverage bitmaps.
- **Gap-buffer text engine**: Keeps file text in a single contiguous gap buffer with a lightweight line-offset index.
- **Event-driven loop**: Sleeps in the kernel (`wait_for_event`) when idle—0% CPU usage.

## Build & Run
```bash
cargo build --release
./target/release/winpad [optional_file.txt]
```

> **Note**: Requires an X11 or XWayland display (`DISPLAY` set). On Wayland desktops (GNOME, KDE, Sway, Hyprland), XWayland is supported out of the box.

## Windows Notepad Features Included
- **Design**: Classic Windows Notepad layout—title bar `*` dirty indicator, `File | Edit | Format | View | Help` menu bar, white editing canvas, Windows blue selection (`#0078D7`), classic scrollbar, and bottom status bar (`Ln, Col | Zoom | LF/CRLF | UTF-8`).
- **Editing**: Gap buffer, multi-step Undo (`Ctrl+Z`), Cut/Copy/Paste (`Ctrl+X/C/V`) via X11 clipboard, Select All (`Ctrl+A`), Delete (`Del`), Time/Date (`F5`).
- **Navigation & Search**: Find (`Ctrl+F`), Find Next (`F3`), Replace (`Ctrl+H`), Go To Line (`Ctrl+G`).
- **View & Format**: Word Wrap toggle, Zoom In/Out/Reset (`Ctrl++`, `Ctrl+-`, `Ctrl+0`), Status Bar toggle.
- **File Operations**: New (`Ctrl+N`), New Window (`Ctrl+Shift+N`), Open (`Ctrl+O`) with built-in lightweight file picker, Save (`Ctrl+S`), Save As (`Ctrl+Shift+S`), and unsaved-changes confirmation prompt.
