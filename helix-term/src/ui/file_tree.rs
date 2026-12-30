use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
};

use helix_view::{
    editor::Action,
    graphics::{Modifier, Rect},
    input::{KeyEvent, MouseButton, MouseEvent, MouseEventKind},
    keyboard::{KeyCode, KeyModifiers},
    Editor,
};
use tui::buffer::Buffer as Surface;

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
        };
        tree.refresh();
        tree
    }

    pub fn toggle(&mut self, active_file: Option<&Path>) {
        if !self.visible {
            self.visible = true;
            self.focused = true;
            self.reveal_file(active_file);
        } else if !self.focused {
            self.focused = true;
            self.reveal_file(active_file);
        } else {
            self.visible = false;
            self.focused = false;
            self.input_mode = InputMode::None;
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
        if let Some(prev) = prev_selected_path {
            if let Some(idx) = self.entries.iter().position(|e| e.path == prev) {
                self.selected = idx;
            }
        }
        if self.selected >= self.entries.len() {
            self.selected = self.entries.len().saturating_sub(1);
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

        // Handle inline prompts first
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
                // Row 0 is header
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
        let border_style = theme.get("ui.window");
        let header_style = theme.get("ui.statusline").add_modifier(Modifier::BOLD);

        surface.set_style(area, bg_style);

        // Draw right vertical separator
        let sep_x = area.x + area.width - 1;
        for y in area.y..area.y + area.height {
            surface.set_stringn(sep_x, y, "│", 1, border_style);
        }

        let inner_w = area.width.saturating_sub(1) as usize;

        // Header line
        let root_name = self
            .root
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.root.to_string_lossy().into_owned());
        let header = format!(" {} ", root_name);
        surface.set_style(Rect::new(area.x, area.y, inner_w as u16, 1), header_style);
        surface.set_stringn(area.x, area.y, &header, inner_w, header_style);

        // Reserve bottom line for inline input prompt if active
        let has_prompt = !matches!(self.input_mode, InputMode::None);
        let list_height = area
            .height
            .saturating_sub(1 + u16::from(has_prompt)) as usize;

        // Keep selected row visible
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
            let icon = if entry.is_dir {
                if entry.is_expanded {
                    "▾ "
                } else {
                    "▸ "
                }
            } else {
                "  "
            };
            let is_active = active_doc_path.as_deref() == Some(entry.path.as_path());
            let marker = if is_active { "● " } else { "" };
            let line = format!(" {indent}{icon}{marker}{}", entry.name);

            let style = if entry_idx == self.selected {
                selected_style
            } else if entry.is_dir {
                dir_style
            } else if is_active {
                theme.get("ui.text.focus").add_modifier(Modifier::BOLD)
            } else {
                text_style
            };

            surface.set_style(Rect::new(area.x, y, inner_w as u16, 1), style);
            surface.set_stringn(area.x, y, &line, inner_w, style);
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
