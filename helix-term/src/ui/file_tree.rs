use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    process::Command,
};

use helix_view::{
    editor::Action,
    graphics::{Color, Modifier, Rect, Style},
    input::{KeyEvent, MouseButton, MouseEvent, MouseEventKind},
    keyboard::{KeyCode, KeyModifiers},
    Theme, Editor,
};
use tui::buffer::Buffer as Surface;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum GitFileStatus {
    Renamed = 1,
    Added = 2,
    Untracked = 3,
    Deleted = 4,
    Modified = 5,
}

impl GitFileStatus {
    fn badge(self) -> &'static str {
        match self {
            Self::Modified => "M",
            Self::Untracked => "?",
            Self::Added => "A",
            Self::Deleted => "D",
            Self::Renamed => "R",
        }
    }

    fn style(self, theme: &Theme) -> Style {
        let color = match self {
            Self::Modified => theme
                .try_get("warning")
                .and_then(|s| s.fg)
                .or_else(|| theme.try_get("diff.delta").and_then(|s| s.fg))
                .unwrap_or(Color::Yellow),
            Self::Untracked | Self::Added => theme
                .try_get("diff.plus")
                .and_then(|s| s.fg)
                .or_else(|| theme.try_get("string").and_then(|s| s.fg))
                .unwrap_or(Color::Green),
            Self::Deleted => theme
                .try_get("error")
                .and_then(|s| s.fg)
                .or_else(|| theme.try_get("diff.minus").and_then(|s| s.fg))
                .unwrap_or(Color::Red),
            Self::Renamed => theme
                .try_get("info")
                .and_then(|s| s.fg)
                .or_else(|| theme.try_get("special").and_then(|s| s.fg))
                .unwrap_or(Color::Blue),
        };
        Style::default().fg(color)
    }
}

#[derive(Debug, Clone)]
struct TreeEntry {
    path: PathBuf,
    name: String,
    depth: usize,
    is_dir: bool,
    is_expanded: bool,
}

#[derive(Debug, Clone)]
enum InputMode {
    None,
    Create { parent: PathBuf, buf: String },
    Rename { target: PathBuf, buf: String },
    ConfirmDelete { target: PathBuf, name: String },
}

pub struct FileTree {
    pub visible: bool,
    pub focused: bool,
    pub width: u16,
    root: PathBuf,
    expanded: HashSet<PathBuf>,
    entries: Vec<TreeEntry>,
    selected: usize,
    scroll: usize,
    show_hidden: bool,
    input_mode: InputMode,
    git_files: HashMap<PathBuf, GitFileStatus>,
    git_dirs: HashMap<PathBuf, GitFileStatus>,
}

impl FileTree {
    pub fn new() -> Self {
        let (root, _) = helix_loader::find_workspace();
        let root = fs::canonicalize(&root).unwrap_or(root);
        let mut expanded = HashSet::new();
        expanded.insert(root.clone());
        let mut tree = Self {
            visible: false,
            focused: false,
            width: 30,
            root,
            expanded,
            entries: Vec::new(),
            selected: 0,
            scroll: 0,
            show_hidden: false,
            input_mode: InputMode::None,
            git_files: HashMap::new(),
            git_dirs: HashMap::new(),
        };
        tree.refresh();
        tree
    }

    /// Pure toggle (`<Space>e`): if visible -> hide; if hidden -> open and focus.
    pub fn toggle(&mut self, active_file: Option<&Path>) {
        if self.visible {
            self.visible = false;
            self.focused = false;
            self.input_mode = InputMode::None;
        } else {
            self.visible = true;
            self.focused = true;
            self.reveal_file(active_file);
        }
    }

    pub fn focus_or_open(&mut self, active_file: Option<&Path>) {
        self.visible = true;
        self.focused = true;
        self.reveal_file(active_file);
    }

    pub fn reveal_file(&mut self, active_file: Option<&Path>) {
        if let Some(file) = active_file {
            let canon = fs::canonicalize(file).unwrap_or_else(|_| file.to_path_buf());
            if canon.starts_with(&self.root) {
                let mut cur = canon.parent();
                while let Some(dir) = cur {
                    self.expanded.insert(dir.to_path_buf());
                    if dir == self.root {
                        break;
                    }
                    cur = dir.parent();
                }
                self.refresh();
                if let Some(idx) = self.entries.iter().position(|e| e.path == canon) {
                    self.selected = idx;
                }
                return;
            }
        }
        self.refresh();
    }

    pub fn refresh(&mut self) {
        let prev_selected_path = self.entries.get(self.selected).map(|e| e.path.clone());
        self.entries.clear();
        self.collect_dir(&self.root.clone(), 0);
        self.refresh_git_status();
        if let Some(prev) = prev_selected_path {
            if let Some(idx) = self.entries.iter().position(|e| e.path == prev) {
                self.selected = idx;
            }
        }
        if self.selected >= self.entries.len() {
            self.selected = self.entries.len().saturating_sub(1);
        }
    }

    pub fn refresh_git_status(&mut self) {
        self.git_files.clear();
        self.git_dirs.clear();

        let Ok(top_out) = Command::new("git")
            .args(["rev-parse", "--show-toplevel"])
            .current_dir(&self.root)
            .output()
        else {
            return;
        };
        if !top_out.status.success() {
            return;
        }
        let repo_root_raw = String::from_utf8_lossy(&top_out.stdout).trim().to_string();
        if repo_root_raw.is_empty() {
            return;
        }
        let repo_root =
            fs::canonicalize(&repo_root_raw).unwrap_or_else(|_| PathBuf::from(repo_root_raw));

        let Ok(status_out) = Command::new("git")
            .args(["status", "--porcelain=v1", "-z", "-uall"])
            .current_dir(&repo_root)
            .output()
        else {
            return;
        };
        if !status_out.status.success() {
            return;
        }

        let mut tokens = status_out
            .stdout
            .split(|&b| b == 0)
            .filter(|s| !s.is_empty());

        while let Some(entry) = tokens.next() {
            if entry.len() < 4 {
                continue;
            }
            let x = entry[0] as char;
            let y = entry[1] as char;
            let rel_path = String::from_utf8_lossy(&entry[3..]).into_owned();
            if matches!(x, 'R' | 'C') {
                // Consume original path token in `-z` format
                let _ = tokens.next();
            }

            let status = if x == '?' || y == '?' {
                GitFileStatus::Untracked
            } else if x == 'R' || y == 'R' {
                GitFileStatus::Renamed
            } else if x == 'D' || y == 'D' {
                GitFileStatus::Deleted
            } else if x == 'A' && y == ' ' {
                GitFileStatus::Added
            } else if x != ' ' || y != ' ' {
                GitFileStatus::Modified
            } else {
                continue;
            };

            let full_path = repo_root.join(rel_path.trim_end_matches('/'));
            self.git_files
                .entry(full_path.clone())
                .and_modify(|s| *s = (*s).max(status))
                .or_insert(status);

            let mut cur = full_path.parent();
            while let Some(parent) = cur {
                if !parent.starts_with(&self.root) {
                    break;
                }
                self.git_dirs
                    .entry(parent.to_path_buf())
                    .and_modify(|s| *s = (*s).max(status))
                    .or_insert(status);
                if parent == self.root {
                    break;
                }
                cur = parent.parent();
            }
        }
    }

    fn collect_dir(&mut self, dir: &Path, depth: usize) {
        let Ok(read_dir) = fs::read_dir(dir) else {
            return;
        };
        let mut children: Vec<(PathBuf, String, bool)> = read_dir
            .filter_map(|e| e.ok())
            .filter_map(|entry| {
                let path = entry.path();
                let name = entry.file_name().to_string_lossy().into_owned();
                if !self.show_hidden && name.starts_with('.') {
                    return None;
                }
                let is_dir = entry.file_type().map(|t| t.is_dir()).unwrap_or(false);
                Some((path, name, is_dir))
            })
            .collect();

        // Directories first, then alphabetical case-insensitive
        children.sort_by(|a, b| {
            b.2.cmp(&a.2)
                .then_with(|| a.1.to_lowercase().cmp(&b.1.to_lowercase()))
        });

        for (path, name, is_dir) in children {
            let is_expanded = is_dir && self.expanded.contains(&path);
            self.entries.push(TreeEntry {
                path: path.clone(),
                name,
                depth,
                is_dir,
                is_expanded,
            });
            if is_expanded {
                self.collect_dir(&path, depth + 1);
            }
        }
    }

    fn selected_parent_dir(&self) -> PathBuf {
        if let Some(entry) = self.entries.get(self.selected) {
            if entry.is_dir {
                return entry.path.clone();
            }
            if let Some(parent) = entry.path.parent() {
                return parent.to_path_buf();
            }
        }
        self.root.clone()
    }

    pub fn handle_key(&mut self, key: KeyEvent, editor: &mut Editor) -> bool {
        if !self.visible || !self.focused {
            return false;
        }

        match &mut self.input_mode {
            InputMode::Create { parent, buf } => {
                match key.code {
                    KeyCode::Esc => {
                        self.input_mode = InputMode::None;
                    }
                    KeyCode::Enter => {
                        let name = buf.trim().to_string();
                        let parent = parent.clone();
                        self.input_mode = InputMode::None;
                        if !name.is_empty() {
                            let target = parent.join(&name);
                            let res = if name.ends_with('/') {
                                fs::create_dir_all(&target)
                            } else {
                                if let Some(p) = target.parent() {
                                    let _ = fs::create_dir_all(p);
                                }
                                fs::OpenOptions::new()
                                    .create(true)
                                    .write(true)
                                    .open(&target)
                                    .map(|_| ())
                            };
                            match res {
                                Ok(()) => {
                                    self.expanded.insert(parent);
                                    self.refresh();
                                    if let Some(idx) =
                                        self.entries.iter().position(|e| e.path == target)
                                    {
                                        self.selected = idx;
                                    }
                                    editor.set_status(format!("Created {name}"));
                                }
                                Err(err) => editor.set_error(format!("Create failed: {err}")),
                            }
                        }
                    }
                    KeyCode::Backspace => {
                        buf.pop();
                    }
                    KeyCode::Char(c) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                        buf.push(c);
                    }
                    _ => {}
                }
                return true;
            }
            InputMode::Rename { target, buf } => {
                match key.code {
                    KeyCode::Esc => {
                        self.input_mode = InputMode::None;
                    }
                    KeyCode::Enter => {
                        let new_name = buf.trim().to_string();
                        let target = target.clone();
                        self.input_mode = InputMode::None;
                        if !new_name.is_empty() {
                            if let Some(parent) = target.parent() {
                                let dest = parent.join(&new_name);
                                match fs::rename(&target, &dest) {
                                    Ok(()) => {
                                        self.refresh();
                                        if let Some(idx) =
                                            self.entries.iter().position(|e| e.path == dest)
                                        {
                                            self.selected = idx;
                                        }
                                        editor.set_status(format!("Renamed to {new_name}"));
                                    }
                                    Err(err) => editor.set_error(format!("Rename failed: {err}")),
                                }
                            }
                        }
                    }
                    KeyCode::Backspace => {
                        buf.pop();
                    }
                    KeyCode::Char(c) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                        buf.push(c);
                    }
                    _ => {}
                }
                return true;
            }
            InputMode::ConfirmDelete { target, name } => {
                let target = target.clone();
                let name = name.clone();
                self.input_mode = InputMode::None;
                if key.code == KeyCode::Char('y') || key.code == KeyCode::Char('Y') {
                    let res = if target.is_dir() {
                        fs::remove_dir_all(&target)
                    } else {
                        fs::remove_file(&target)
                    };
                    match res {
                        Ok(()) => {
                            self.expanded.remove(&target);
                            self.refresh();
                            editor.set_status(format!("Deleted {name}"));
                        }
                        Err(err) => editor.set_error(format!("Delete failed: {err}")),
                    }
                } else {
                    editor.set_status("Delete cancelled");
                }
                return true;
            }
            InputMode::None => {}
        }

        // Ctrl-l jumps focus back to the editor while keeping sidebar open
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('l') {
            self.focused = false;
            return true;
        }

        match key.code {
            KeyCode::Char('q') | KeyCode::Esc => {
                self.visible = false;
                self.focused = false;
            }
            KeyCode::Char('j') | KeyCode::Down => {
                if !self.entries.is_empty() && self.selected + 1 < self.entries.len() {
                    self.selected += 1;
                }
            }
            KeyCode::Char('k') | KeyCode::Up => {
                self.selected = self.selected.saturating_sub(1);
            }
            KeyCode::Char('g') => {
                self.selected = 0;
            }
            KeyCode::Char('G') => {
                self.selected = self.entries.len().saturating_sub(1);
            }
            KeyCode::Enter | KeyCode::Char('l') | KeyCode::Right => {
                self.open_or_toggle(editor, Action::Replace);
            }
            KeyCode::Char('v') => {
                self.open_or_toggle(editor, Action::VerticalSplit);
            }
            KeyCode::Char('s') => {
                self.open_or_toggle(editor, Action::HorizontalSplit);
            }
            KeyCode::Char('h') | KeyCode::Left => {
                if let Some(entry) = self.entries.get(self.selected).cloned() {
                    if entry.is_dir && entry.is_expanded {
                        self.expanded.remove(&entry.path);
                        self.refresh();
                    } else if let Some(parent) = entry.path.parent() {
                        if let Some(idx) = self.entries.iter().position(|e| e.path == parent) {
                            self.selected = idx;
                        }
                    }
                }
            }
            KeyCode::Char('a') => {
                let parent = self.selected_parent_dir();
                self.input_mode = InputMode::Create {
                    parent,
                    buf: String::new(),
                };
            }
            KeyCode::Char('r') => {
                if let Some(entry) = self.entries.get(self.selected).cloned() {
                    self.input_mode = InputMode::Rename {
                        target: entry.path,
                        buf: entry.name,
                    };
                }
            }
            KeyCode::Char('d') => {
                if let Some(entry) = self.entries.get(self.selected).cloned() {
                    self.input_mode = InputMode::ConfirmDelete {
                        target: entry.path,
                        name: entry.name,
                    };
                }
            }
            KeyCode::Char('H') => {
                self.show_hidden = !self.show_hidden;
                self.refresh();
                editor.set_status(if self.show_hidden {
                    "Showing hidden files"
                } else {
                    "Hiding hidden files"
                });
            }
            KeyCode::Char('R') => {
                self.refresh();
                editor.set_status("Refreshed file tree");
            }
            KeyCode::Char('+') | KeyCode::Char('>') => {
                self.width = (self.width + 4).min(60);
            }
            KeyCode::Char('-') | KeyCode::Char('<') => {
                self.width = self.width.saturating_sub(4).max(18);
            }
            _ => {}
        }
        true
    }

    fn open_or_toggle(&mut self, editor: &mut Editor, action: Action) {
        let Some(entry) = self.entries.get(self.selected).cloned() else {
            return;
        };
        if entry.is_dir {
            if entry.is_expanded {
                self.expanded.remove(&entry.path);
            } else {
                self.expanded.insert(entry.path);
            }
            self.refresh();
        } else {
            match editor.open(&entry.path, action) {
                Ok(_) => {
                    self.focused = false;
                }
                Err(err) => editor.set_error(format!("Failed to open file: {err}")),
            }
        }
    }

    pub fn handle_mouse(&mut self, event: &MouseEvent, area: Rect, editor: &mut Editor) -> bool {
        if !self.visible {
            return false;
        }
        let col = event.column;
        let row = event.row;
        if col < area.x || col >= area.x + area.width || row < area.y || row >= area.y + area.height
        {
            if matches!(event.kind, MouseEventKind::Down(MouseButton::Left)) {
                self.focused = false;
            }
            return false;
        }

        match event.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                self.focused = true;
                if row > area.y {
                    let idx = self.scroll + (row - area.y - 1) as usize;
                    if idx < self.entries.len() {
                        self.selected = idx;
                        self.open_or_toggle(editor, Action::Replace);
                    }
                }
                true
            }
            MouseEventKind::ScrollDown => {
                if self.scroll + 3 < self.entries.len() {
                    self.scroll += 3;
                }
                true
            }
            MouseEventKind::ScrollUp => {
                self.scroll = self.scroll.saturating_sub(3);
                true
            }
            _ => true,
        }
    }

    pub fn render(&mut self, area: Rect, surface: &mut Surface, editor: &Editor) {
        if !self.visible || area.width < 6 || area.height < 3 {
            return;
        }

        let theme = &editor.theme;
        let bg_style = theme.get("ui.background.separator");
        let text_style = theme.get("ui.text");
        let dir_style = theme.get("keyword").add_modifier(Modifier::BOLD);
        let selected_style = if self.focused {
            theme.get("ui.menu.selected")
        } else {
            theme.get("ui.cursorline.primary")
        };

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
        let header_style = if self.focused {
            theme
                .get("ui.statusline")
                .fg(accent_fg)
                .add_modifier(Modifier::BOLD)
        } else {
            theme
                .try_get("ui.statusline.inactive")
                .unwrap_or_else(|| theme.get("ui.statusline"))
        };

        surface.set_style(area, bg_style);

        // Draw right vertical separator with focus-aware highlight
        let sep_x = area.x + area.width - 1;
        for y in area.y..area.y + area.height {
            surface.set_stringn(sep_x, y, "│", 1, border_style);
        }

        let inner_w = area.width.saturating_sub(1) as usize;

        // Header line with Nerd Font folder tree icon
        let root_name = self
            .root
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.root.to_string_lossy().into_owned());
        let header = format!(" \u{e5fe} {} ", root_name);
        surface.set_style(Rect::new(area.x, area.y, inner_w as u16, 1), header_style);
        surface.set_stringn(area.x, area.y, &header, inner_w, header_style);

        let has_prompt = !matches!(self.input_mode, InputMode::None);
        let list_height = area
            .height
            .saturating_sub(1 + u16::from(has_prompt)) as usize;

        if self.selected < self.scroll {
            self.scroll = self.selected;
        } else if list_height > 0 && self.selected >= self.scroll + list_height {
            self.scroll = self.selected + 1 - list_height;
        }

        let active_doc_path = editor
            .tree
            .try_get(editor.tree.focus)
            .and_then(|v| editor.document(v.doc))
            .and_then(|d| d.path())
            .and_then(|p| fs::canonicalize(p).ok());

        for row_idx in 0..list_height {
            let entry_idx = self.scroll + row_idx;
            let Some(entry) = self.entries.get(entry_idx) else {
                break;
            };
            let y = area.y + 1 + row_idx as u16;
            let indent = "  ".repeat(entry.depth);
            let icon = nerd_font_icon(&entry.name, entry.is_dir, entry.is_expanded);
            let is_active = active_doc_path.as_deref() == Some(entry.path.as_path());
            let git_status = if entry.is_dir {
                self.git_dirs.get(&entry.path).copied()
            } else {
                self.git_files.get(&entry.path).copied()
            };

            let is_selected = entry_idx == self.selected;
            let mut row_style = if is_selected {
                selected_style
            } else if entry.is_dir {
                dir_style
            } else if is_active {
                theme.get("ui.text.focus").add_modifier(Modifier::BOLD)
            } else {
                text_style
            };

            if !is_selected && !entry.is_dir {
                if let Some(gs) = git_status {
                    if let Some(fg) = gs.style(theme).fg {
                        row_style = row_style.fg(fg);
                    }
                }
            }

            let reserve_right = if git_status.is_some() { 2usize } else { 0usize };
            let name_max_w = inner_w.saturating_sub(reserve_right);
            let line = format!(" {indent}{icon}{}", entry.name);

            surface.set_style(Rect::new(area.x, y, inner_w as u16, 1), row_style);
            surface.set_stringn(area.x, y, &line, name_max_w, row_style);

            if let Some(gs) = git_status {
                if inner_w >= 4 {
                    let badge = if entry.is_dir { "●" } else { gs.badge() };
                    let mut badge_style = row_style.patch(gs.style(theme)).add_modifier(Modifier::BOLD);
                    if is_selected {
                        if let Some(bg) = selected_style.bg {
                            badge_style = badge_style.bg(bg);
                        }
                    }
                    let bx = area.x + (inner_w.saturating_sub(2)) as u16;
                    surface.set_stringn(bx, y, badge, 1, badge_style);
                }
            }
        }

        if has_prompt {
            let prompt_y = area.y + area.height - 1;
            let prompt_style = theme.get("ui.popup");
            let prompt_text = match &self.input_mode {
                InputMode::Create { buf, .. } => format!("New: {buf}_"),
                InputMode::Rename { buf, .. } => format!("Ren: {buf}_"),
                InputMode::ConfirmDelete { name, .. } => format!("Del {name}? y/N"),
                InputMode::None => String::new(),
            };
            surface.set_style(Rect::new(area.x, prompt_y, inner_w as u16, 1), prompt_style);
            surface.set_stringn(area.x, prompt_y, &prompt_text, inner_w, prompt_style);
        }
    }
}

fn nerd_font_icon(name: &str, is_dir: bool, is_expanded: bool) -> &'static str {
    if is_dir {
        return if is_expanded {
            "\u{e5fe} " // 
        } else {
            "\u{e5ff} " // 
        };
    }

    let lower = name.to_ascii_lowercase();
    match lower.as_str() {
        "dockerfile" | "containerfile" | ".dockerignore" | "docker-compose.yml"
        | "docker-compose.yaml" => return "\u{f308} ", // 
        ".gitignore" | ".gitattributes" | ".gitmodules" | "commit_editmsg" => {
            return "\u{e702} " // 
        }
        "cmakelists.txt" | "makefile" | "gnumakefile" => return "\u{e615} ", // 
        "cargo.toml" | "cargo.lock" => return "\u{e7a8} ",                   // 
        _ => {}
    }

    let ext = Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    match ext.as_str() {
        "rs" => "\u{e7a8} ",                                 //  Rust
        "c" | "h" => "\u{e61e} ",                            //  C
        "cpp" | "cc" | "cxx" | "hpp" | "hh" | "hxx" => "\u{e61d} ", //  C++
        "zig" => "\u{e6a9} ",                                //  Zig
        "py" | "pyi" | "pyw" => "\u{e606} ",                 //  Python
        "ts" | "mts" | "cts" => "\u{e628} ",                 //  TypeScript
        "tsx" | "jsx" => "\u{e7ba} ",                        //  TSX/JSX
        "js" | "mjs" | "cjs" => "\u{e60c} ",                 //  JavaScript
        "go" => "\u{e627} ",                                 //  Go
        "lua" => "\u{e620} ",                                //  Lua
        "json" | "jsonc" | "jsonl" => "\u{e60b} ",           //  JSON
        "toml" => "\u{e6b2} ",                               //  TOML
        "yaml" | "yml" => "\u{e615} ",                       //  YAML
        "md" | "markdown" => "\u{e609} ",                    //  Markdown
        "sh" | "bash" | "zsh" | "fish" => "\u{e795} ",       //  Shell
        "dockerfile" => "\u{f308} ",                         //  Docker
        "html" | "htm" => "\u{e736} ",                       //  HTML
        "css" | "scss" | "less" => "\u{e749} ",              //  CSS
        "sql" => "\u{e706} ",                                //  SQL
        "nix" => "\u{f313} ",                                //  Nix
        "cmake" => "\u{e615} ",                              //  CMake
        "vue" => "\u{f0844} ",                               // 󰡄 Vue
        "svelte" => "\u{e697} ",                             //  Svelte
        "proto" => "\u{e615} ",                              //  Proto
        "lock" => "\u{f023} ",                               //  Lock
        _ => "\u{f0219} ",                                   // 󰈙 Default file
    }
}
