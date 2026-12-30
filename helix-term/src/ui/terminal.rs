use std::{
    ffi::CString,
    fs::File,
    io::{Read, Write},
    os::fd::{FromRawFd, RawFd},
    ptr,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    thread,
};

use helix_core::Position;
use helix_view::{
    graphics::{Color, CursorKind, Modifier, Rect, Style, UnderlineStyle},
    input::{KeyEvent, MouseButton, MouseEvent, MouseEventKind},
    keyboard::{KeyCode, KeyModifiers},
    Editor,
};
use parking_lot::Mutex;
use tui::buffer::Buffer as Surface;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TerminalLayout {
    Float,
    Bottom,
}

struct PtySession {
    master_fd: RawFd,
    master_write: File,
    child_pid: libc::pid_t,
    parser: Arc<Mutex<vt100::Parser>>,
    alive: Arc<AtomicBool>,
    rows: u16,
    cols: u16,
}

impl PtySession {
    fn spawn(rows: u16, cols: u16) -> std::io::Result<Self> {
        let rows = rows.max(4);
        let cols = cols.max(10);

        let mut master: libc::c_int = -1;
        let mut slave: libc::c_int = -1;
        let mut ws = libc::winsize {
            ws_row: rows,
            ws_col: cols,
            ws_xpixel: 0,
            ws_ypixel: 0,
        };

        let ret = unsafe {
            libc::openpty(
                &mut master,
                &mut slave,
                ptr::null_mut(),
                ptr::null_mut(),
                &mut ws,
            )
        };
        if ret != 0 {
            return Err(std::io::Error::last_os_error());
        }

        let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".to_string());
        let shell_c = CString::new(shell.as_str()).unwrap_or_else(|_| CString::new("/bin/sh").unwrap());

        let pid = unsafe { libc::fork() };
        if pid < 0 {
            unsafe {
                libc::close(master);
                libc::close(slave);
            }
            return Err(std::io::Error::last_os_error());
        }

        if pid == 0 {
            // Child process
            unsafe {
                libc::close(master);
                libc::setsid();
                libc::ioctl(slave, libc::TIOCSCTTY as _, 0);
                libc::dup2(slave, libc::STDIN_FILENO);
                libc::dup2(slave, libc::STDOUT_FILENO);
                libc::dup2(slave, libc::STDERR_FILENO);
                if slave > 2 {
                    libc::close(slave);
                }
                std::env::set_var("TERM", "xterm-256color");
                std::env::set_var("COLORTERM", "truecolor");
                let argv = [shell_c.as_ptr(), ptr::null()];
                libc::execvp(shell_c.as_ptr(), argv.as_ptr());
                libc::_exit(127);
            }
        }

        // Parent process
        unsafe {
            libc::close(slave);
        }

        let read_fd = unsafe { libc::dup(master) };
        if read_fd < 0 {
            unsafe { libc::close(master) };
            return Err(std::io::Error::last_os_error());
        }

        let master_write = unsafe { File::from_raw_fd(master) };
        let mut master_read = unsafe { File::from_raw_fd(read_fd) };
        let parser = Arc::new(Mutex::new(vt100::Parser::new(rows, cols, 1000)));
        let alive = Arc::new(AtomicBool::new(true));

        let parser_clone = Arc::clone(&parser);
        let alive_clone = Arc::clone(&alive);
        thread::spawn(move || {
            let mut buf = [0u8; 4096];
            loop {
                match master_read.read(&mut buf) {
                    Ok(0) | Err(_) => {
                        alive_clone.store(false, Ordering::SeqCst);
                        helix_event::request_redraw();
                        break;
                    }
                    Ok(n) => {
                        parser_clone.lock().process(&buf[..n]);
                        helix_event::request_redraw();
                    }
                }
            }
        });

        Ok(Self {
            master_fd: master,
            master_write,
            child_pid: pid,
            parser,
            alive,
            rows,
            cols,
        })
    }

    fn is_alive(&self) -> bool {
        self.alive.load(Ordering::SeqCst)
    }

    fn resize(&mut self, rows: u16, cols: u16) {
        let rows = rows.max(2);
        let cols = cols.max(4);
        if self.rows == rows && self.cols == cols {
            return;
        }
        self.rows = rows;
        self.cols = cols;
        self.parser.lock().set_size(rows, cols);
        let ws = libc::winsize {
            ws_row: rows,
            ws_col: cols,
            ws_xpixel: 0,
            ws_ypixel: 0,
        };
        unsafe {
            libc::ioctl(self.master_fd, libc::TIOCSWINSZ as _, &ws);
        }
    }

    fn write_bytes(&mut self, data: &[u8]) {
        let _ = self.master_write.write_all(data);
        let _ = self.master_write.flush();
    }
}

impl Drop for PtySession {
    fn drop(&mut self) {
        unsafe {
            libc::kill(self.child_pid, libc::SIGHUP);
            let mut status: libc::c_int = 0;
            libc::waitpid(self.child_pid, &mut status, libc::WNOHANG);
        }
    }
}

pub struct EmbeddedTerminal {
    pub visible: bool,
    pub focused: bool,
    pub layout: TerminalLayout,
    pub bottom_height: u16,
    session: Option<PtySession>,
    last_inner_area: Rect,
    last_outer_area: Rect,
}

impl EmbeddedTerminal {
    pub fn new() -> Self {
        Self {
            visible: false,
            focused: false,
            layout: TerminalLayout::Float,
            bottom_height: 12,
            session: None,
            last_inner_area: Rect::default(),
            last_outer_area: Rect::default(),
        }
    }

    pub fn is_bottom_visible(&self) -> bool {
        self.visible && self.layout == TerminalLayout::Bottom
    }

    pub fn is_float_visible(&self) -> bool {
        self.visible && self.layout == TerminalLayout::Float
    }

    fn ensure_session(&mut self, editor: &mut Editor) {
        let dead = self.session.as_ref().is_none_or(|s| !s.is_alive());
        if dead {
            let rows = self.last_inner_area.height.max(12);
            let cols = self.last_inner_area.width.max(40);
            match PtySession::spawn(rows, cols) {
                Ok(sess) => self.session = Some(sess),
                Err(err) => {
                    editor.set_error(format!("Failed to spawn terminal: {err}"));
                    self.visible = false;
                    self.focused = false;
                }
            }
        }
    }

    pub fn toggle(&mut self, layout: TerminalLayout, editor: &mut Editor) {
        if self.visible && self.layout == layout && self.focused {
            self.visible = false;
            self.focused = false;
            return;
        }
        self.layout = layout;
        self.visible = true;
        self.focused = true;
        self.ensure_session(editor);
    }

    pub fn check_alive(&mut self) {
        if let Some(sess) = &self.session {
            if !sess.is_alive() {
                self.session = None;
                self.visible = false;
                self.focused = false;
            }
        }
    }

    pub fn handle_key(&mut self, key: KeyEvent) -> bool {
        if !self.visible || !self.focused {
            return false;
        }

        // Ctrl-\ (0x1c, decoded as Ctrl-\ or Ctrl-4 in legacy terminals) hides terminal
        if key.modifiers.contains(KeyModifiers::CONTROL)
            && matches!(key.code, KeyCode::Char('\\') | KeyCode::Char('4'))
        {
            self.visible = false;
            self.focused = false;
            return true;
        }

        // Alt-e returns focus to editor (keeping bottom terminal open)
        if key.modifiers.contains(KeyModifiers::ALT) && key.code == KeyCode::Char('e') {
            self.focused = false;
            if self.layout == TerminalLayout::Float {
                self.visible = false;
            }
            return true;
        }

        let Some(sess) = &mut self.session else {
            self.visible = false;
            self.focused = false;
            return true;
        };

        if let Some(bytes) = key_to_ansi(key) {
            sess.write_bytes(&bytes);
        }
        true
    }

    pub fn handle_paste(&mut self, contents: &str) -> bool {
        if !self.visible || !self.focused {
            return false;
        }
        if let Some(sess) = &mut self.session {
            sess.write_bytes(contents.as_bytes());
        }
        true
    }

    pub fn handle_mouse(&mut self, event: &MouseEvent) -> bool {
        if !self.visible {
            return false;
        }
        let area = self.last_outer_area;
        let inside = event.column >= area.x
            && event.column < area.x + area.width
            && event.row >= area.y
            && event.row < area.y + area.height;

        if inside {
            if matches!(event.kind, MouseEventKind::Down(MouseButton::Left)) {
                self.focused = true;
            }
            return true;
        } else if matches!(event.kind, MouseEventKind::Down(MouseButton::Left)) {
            self.focused = false;
            if self.layout == TerminalLayout::Float {
                self.visible = false;
            }
        }
        false
    }

    pub fn render(&mut self, area: Rect, surface: &mut Surface, editor: &Editor) {
        self.check_alive();
        if !self.visible || area.width < 12 || area.height < 5 {
            return;
        }

        let outer = match self.layout {
            TerminalLayout::Float => {
                let w = ((area.width as u32 * 82) / 100).max(20).min(area.width as u32) as u16;
                let h = ((area.height as u32 * 76) / 100)
                    .max(8)
                    .min(area.height.saturating_sub(2) as u32) as u16;
                let x = area.x + (area.width.saturating_sub(w)) / 2;
                let y = area.y + (area.height.saturating_sub(h)) / 2;
                Rect::new(x, y, w, h)
            }
            TerminalLayout::Bottom => area,
        };
        self.last_outer_area = outer;

        let theme = &editor.theme;
        let bg_style = theme.get("ui.background");
        let accent_fg = theme
            .try_get("special")
            .and_then(|s| s.fg)
            .or_else(|| theme.try_get("keyword").and_then(|s| s.fg))
            .unwrap_or(Color::Blue);
        let border_style = if self.focused {
            Style::default().fg(accent_fg).add_modifier(Modifier::BOLD)
        } else {
            theme.get("ui.window")
        };
        let title_style = if self.focused {
            theme
                .get("ui.statusline")
                .fg(accent_fg)
                .add_modifier(Modifier::BOLD)
        } else {
            theme
                .try_get("ui.statusline.inactive")
                .unwrap_or_else(|| theme.get("ui.statusline"))
        };

        surface.set_style(outer, bg_style);

        let inner = match self.layout {
            TerminalLayout::Float => {
                // Draw rounded box border
                let right = outer.x + outer.width - 1;
                let bottom = outer.y + outer.height - 1;
                surface.set_stringn(outer.x, outer.y, "╭", 1, border_style);
                surface.set_stringn(right, outer.y, "╮", 1, border_style);
                surface.set_stringn(outer.x, bottom, "╰", 1, border_style);
                surface.set_stringn(right, bottom, "╯", 1, border_style);
                for x in (outer.x + 1)..right {
                    surface.set_stringn(x, outer.y, "─", 1, border_style);
                    surface.set_stringn(x, bottom, "─", 1, border_style);
                }
                for y in (outer.y + 1)..bottom {
                    surface.set_stringn(outer.x, y, "│", 1, border_style);
                    surface.set_stringn(right, y, "│", 1, border_style);
                }
                let title = " Terminal (Float) │ Ctrl-\\ hide │ Alt-e editor ";
                surface.set_stringn(
                    outer.x + 2,
                    outer.y,
                    title,
                    outer.width.saturating_sub(4) as usize,
                    title_style,
                );
                Rect::new(
                    outer.x + 1,
                    outer.y + 1,
                    outer.width.saturating_sub(2),
                    outer.height.saturating_sub(2),
                )
            }
            TerminalLayout::Bottom => {
                for x in outer.x..(outer.x + outer.width) {
                    surface.set_stringn(x, outer.y, "─", 1, border_style);
                }
                let title = " Terminal (Bottom) │ Ctrl-\\ hide │ Alt-e editor ";
                surface.set_stringn(
                    outer.x + 1,
                    outer.y,
                    title,
                    outer.width.saturating_sub(2) as usize,
                    title_style,
                );
                Rect::new(
                    outer.x,
                    outer.y + 1,
                    outer.width,
                    outer.height.saturating_sub(1),
                )
            }
        };

        self.last_inner_area = inner;
        if inner.width == 0 || inner.height == 0 {
            return;
        }

        let Some(sess) = &mut self.session else {
            return;
        };
        sess.resize(inner.height, inner.width);

        let parser = sess.parser.lock();
        let screen = parser.screen();

        for row in 0..inner.height {
            for col in 0..inner.width {
                let Some(cell) = screen.cell(row, col) else {
                    continue;
                };
                if cell.is_wide_continuation() {
                    continue;
                }
                let mut style = Style::default();
                style = style.fg(vt_color(cell.fgcolor()));
                style = style.bg(vt_color(cell.bgcolor()));
                if cell.bold() {
                    style = style.add_modifier(Modifier::BOLD);
                }
                if cell.italic() {
                    style = style.add_modifier(Modifier::ITALIC);
                }
                if cell.underline() {
                    style = style.underline_style(UnderlineStyle::Line);
                }
                if cell.inverse() {
                    style = style.add_modifier(Modifier::REVERSED);
                }

                let contents = cell.contents();
                let ch = if contents.is_empty() { " " } else { &contents };
                surface.set_stringn(
                    inner.x + col,
                    inner.y + row,
                    ch,
                    (inner.width - col) as usize,
                    style,
                );
            }
        }
    }

    pub fn cursor(&self) -> (Option<Position>, CursorKind) {
        if !self.visible || !self.focused {
            return (None, CursorKind::Hidden);
        }
        let Some(sess) = &self.session else {
            return (None, CursorKind::Hidden);
        };
        let parser = sess.parser.lock();
        let screen = parser.screen();
        if screen.hide_cursor() {
            return (None, CursorKind::Hidden);
        }
        let (r, c) = screen.cursor_position();
        let row = (self.last_inner_area.y + r) as usize;
        let col = (self.last_inner_area.x + c) as usize;
        (Some(Position::new(row, col)), CursorKind::Bar)
    }
}

fn vt_color(c: vt100::Color) -> Color {
    match c {
        vt100::Color::Default => Color::Reset,
        vt100::Color::Idx(i) => Color::Indexed(i),
        vt100::Color::Rgb(r, g, b) => Color::Rgb(r, g, b),
    }
}

fn key_to_ansi(key: KeyEvent) -> Option<Vec<u8>> {
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    let alt = key.modifiers.contains(KeyModifiers::ALT);

    match key.code {
        KeyCode::Char(c) => {
            if ctrl {
                let b = match c {
                    'a'..='z' => (c as u8) - b'a' + 1,
                    'A'..='Z' => (c as u8) - b'A' + 1,
                    '[' => 0x1b,
                    '\\' => 0x1c,
                    ']' => 0x1d,
                    '^' => 0x1e,
                    '_' => 0x1f,
                    ' ' | '@' => 0x00,
                    _ => return None,
                };
                if alt {
                    Some(vec![0x1b, b])
                } else {
                    Some(vec![b])
                }
            } else {
                let mut out = Vec::with_capacity(5);
                if alt {
                    out.push(0x1b);
                }
                let mut buf = [0u8; 4];
                out.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
                Some(out)
            }
        }
        KeyCode::Enter => Some(vec![b'\r']),
        KeyCode::Backspace => Some(vec![0x7f]),
        KeyCode::Tab => {
            if key.modifiers.contains(KeyModifiers::SHIFT) {
                Some(b"\x1b[Z".to_vec())
            } else {
                Some(vec![b'\t'])
            }
        }
        KeyCode::Esc => Some(vec![0x1b]),
        KeyCode::Up => Some(b"\x1b[A".to_vec()),
        KeyCode::Down => Some(b"\x1b[B".to_vec()),
        KeyCode::Right => Some(b"\x1b[C".to_vec()),
        KeyCode::Left => Some(b"\x1b[D".to_vec()),
        KeyCode::Home => Some(b"\x1b[H".to_vec()),
        KeyCode::End => Some(b"\x1b[F".to_vec()),
        KeyCode::PageUp => Some(b"\x1b[5~".to_vec()),
        KeyCode::PageDown => Some(b"\x1b[6~".to_vec()),
        KeyCode::Delete => Some(b"\x1b[3~".to_vec()),
        KeyCode::Insert => Some(b"\x1b[2~".to_vec()),
        KeyCode::F(n) => match n {
            1 => Some(b"\x1bOP".to_vec()),
            2 => Some(b"\x1bOQ".to_vec()),
            3 => Some(b"\x1bOR".to_vec()),
            4 => Some(b"\x1bOS".to_vec()),
            5 => Some(b"\x1b[15~".to_vec()),
            6 => Some(b"\x1b[17~".to_vec()),
            7 => Some(b"\x1b[18~".to_vec()),
            8 => Some(b"\x1b[19~".to_vec()),
            9 => Some(b"\x1b[20~".to_vec()),
            10 => Some(b"\x1b[21~".to_vec()),
            11 => Some(b"\x1b[23~".to_vec()),
            12 => Some(b"\x1b[24~".to_vec()),
            _ => None,
        },
        _ => None,
    }
}
