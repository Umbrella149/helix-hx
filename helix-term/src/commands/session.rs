use super::*;
use helix_core::{graphemes::next_grapheme_boundary, Position, Range, Selection};
use helix_view::{
    editor::Action,
    tree::{Layout, LayoutSnapshot},
    DocumentId, Editor, View,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionDoc {
    pub path: PathBuf,
    pub line: usize,
    pub col: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SessionSplitAxis {
    Horizontal,
    Vertical,
}

impl From<Layout> for SessionSplitAxis {
    fn from(layout: Layout) -> Self {
        match layout {
            Layout::Horizontal => Self::Horizontal,
            Layout::Vertical => Self::Vertical,
        }
    }
}

impl From<SessionSplitAxis> for Layout {
    fn from(axis: SessionSplitAxis) -> Self {
        match axis {
            SessionSplitAxis::Horizontal => Self::Horizontal,
            SessionSplitAxis::Vertical => Self::Vertical,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum SessionLayoutNode {
    Leaf {
        path: PathBuf,
        line: usize,
        col: usize,
        #[serde(default)]
        focused: bool,
    },
    Split {
        axis: SessionSplitAxis,
        children: Vec<SessionLayoutNode>,
    },
}

impl SessionLayoutNode {
    fn from_snapshot(snap: LayoutSnapshot<(PathBuf, usize, usize)>) -> Self {
        match snap {
            LayoutSnapshot::Leaf {
                data: (path, line, col),
                focused,
            } => Self::Leaf {
                path,
                line,
                col,
                focused,
            },
            LayoutSnapshot::Split { layout, children } => Self::Split {
                axis: layout.into(),
                children: children.into_iter().map(Self::from_snapshot).collect(),
            },
        }
    }

    fn collect_paths(&self, out: &mut Vec<(PathBuf, usize, usize)>) {
        match self {
            Self::Leaf {
                path, line, col, ..
            } => out.push((path.clone(), *line, *col)),
            Self::Split { children, .. } => {
                for ch in children {
                    ch.collect_paths(out);
                }
            }
        }
    }

    fn to_doc_snapshot(
        &self,
        path_to_doc: &HashMap<PathBuf, DocumentId>,
    ) -> Option<LayoutSnapshot<(DocumentId, usize, usize)>> {
        match self {
            Self::Leaf {
                path,
                line,
                col,
                focused,
            } => {
                let canon = fs::canonicalize(path).unwrap_or_else(|_| path.clone());
                let &doc_id = path_to_doc
                    .get(&canon)
                    .or_else(|| path_to_doc.get(path))?;
                Some(LayoutSnapshot::Leaf {
                    data: (doc_id, *line, *col),
                    focused: *focused,
                })
            }
            Self::Split { axis, children } => {
                let mut valid_children: Vec<_> = children
                    .iter()
                    .filter_map(|c| c.to_doc_snapshot(path_to_doc))
                    .collect();
                match valid_children.len() {
                    0 => None,
                    1 => Some(valid_children.pop().unwrap()),
                    _ => Some(LayoutSnapshot::Split {
                        layout: (*axis).into(),
                        children: valid_children,
                    }),
                }
            }
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionData {
    pub workspace: PathBuf,
    pub active_doc: Option<PathBuf>,
    pub documents: Vec<SessionDoc>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layout: Option<SessionLayoutNode>,
}

fn sessions_dir() -> PathBuf {
    helix_loader::data_dir().join("sessions")
}

fn fnv1a_hex(input: &str) -> String {
    let mut hash: u64 = 0xcbf29ce484222325;
    for byte in input.as_bytes() {
        hash ^= *byte as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{hash:016x}")
}

fn workspace_session_path(workspace: &Path) -> PathBuf {
    let key = fnv1a_hex(&workspace.to_string_lossy());
    sessions_dir().join(format!("{key}.json"))
}

fn last_session_path() -> PathBuf {
    sessions_dir().join("last.json")
}

pub fn save_session(editor: &Editor) -> anyhow::Result<usize> {
    let (workspace, _) = helix_loader::find_workspace();
    let workspace = fs::canonicalize(&workspace).unwrap_or(workspace);

    let active_view_id = editor.tree.focus;
    let active_doc_id = editor.tree.try_get(active_view_id).map(|v| v.doc);
    let active_doc = active_doc_id
        .and_then(|id| editor.document(id))
        .and_then(|d| d.path())
        .map(|p| fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf()));

    // Snapshot the full split tree layout with per-pane file path & cursor coords
    let layout = editor
        .tree
        .snapshot(|view| {
            let doc = editor.document(view.doc)?;
            let path = doc.path()?;
            let canon = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
            let text = doc.text().slice(..);
            let cursor = doc
                .selections()
                .get(&view.id)
                .map(|sel| sel.primary().cursor(text))
                .unwrap_or(0);
            let pos = helix_core::coords_at_pos(text, cursor);
            Some((canon, pos.row, pos.col))
        })
        .map(SessionLayoutNode::from_snapshot);

    let mut documents = Vec::new();
    for doc in editor.documents() {
        let Some(path) = doc.path() else {
            continue;
        };
        let path = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        let text = doc.text().slice(..);
        let pos = editor
            .tree
            .views()
            .find(|(v, is_foc)| v.doc == doc.id() && *is_foc)
            .or_else(|| editor.tree.views().find(|(v, _)| v.doc == doc.id()))
            .and_then(|(v, _)| doc.selections().get(&v.id))
            .or_else(|| doc.selections().values().next())
            .map(|sel| {
                let cursor = sel.primary().cursor(text);
                helix_core::coords_at_pos(text, cursor)
            })
            .unwrap_or(Position::new(0, 0));
        documents.push(SessionDoc {
            path,
            line: pos.row,
            col: pos.col,
        });
    }

    if documents.is_empty() {
        return Ok(0);
    }

    let count = documents.len();
    let data = SessionData {
        workspace: workspace.clone(),
        active_doc,
        documents,
        layout,
    };

    let dir = sessions_dir();
    fs::create_dir_all(&dir)?;
    let json = serde_json::to_string_pretty(&data)?;
    fs::write(workspace_session_path(&workspace), &json)?;
    fs::write(last_session_path(), &json)?;
    Ok(count)
}

fn set_doc_cursor_for_view(doc: &mut Document, view_id: ViewId, line: usize, col: usize) {
    doc.ensure_view_init(view_id);
    let text = doc.text().slice(..);
    let row = line.min(text.len_lines().saturating_sub(1));
    let line_start = text.line_to_char(row);
    let line_len = text.line(row).len_chars();
    let clamped_col = col.min(line_len.saturating_sub(1));
    let pos = (line_start + clamped_col).min(text.len_chars());
    let next = next_grapheme_boundary(text, pos);
    let range = if next > pos {
        Range::new(pos, next)
    } else {
        Range::point(pos)
    };
    doc.set_selection(view_id, Selection::single(range.anchor, range.head));
}

pub fn restore_session(editor: &mut Editor, use_last: bool) -> anyhow::Result<usize> {
    let path = if use_last {
        last_session_path()
    } else {
        let (workspace, _) = helix_loader::find_workspace();
        let workspace = fs::canonicalize(&workspace).unwrap_or(workspace);
        workspace_session_path(&workspace)
    };

    if !path.exists() {
        anyhow::bail!("No saved session found");
    }

    let raw = fs::read_to_string(&path)?;
    let data: SessionData = serde_json::from_str(&raw)?;

    let mut path_to_doc: HashMap<PathBuf, DocumentId> = HashMap::new();
    let mut restored = 0usize;
    let mut active_doc_id = None;

    // Collect all files referenced in documents list and layout leaves
    let mut all_docs: Vec<(PathBuf, usize, usize)> = data
        .documents
        .iter()
        .map(|d| (d.path.clone(), d.line, d.col))
        .collect();
    if let Some(layout) = &data.layout {
        let mut layout_paths = Vec::new();
        layout.collect_paths(&mut layout_paths);
        for (p, l, c) in layout_paths {
            if !all_docs.iter().any(|(ep, _, _)| ep == &p) {
                all_docs.push((p, l, c));
            }
        }
    }

    for (idx, (doc_path, line, col)) in all_docs.iter().enumerate() {
        if !doc_path.exists() {
            continue;
        }
        let action = if idx == 0 {
            Action::Replace
        } else {
            Action::Load
        };
        if let Ok(doc_id) = editor.open(doc_path, action) {
            let canon = fs::canonicalize(doc_path).unwrap_or_else(|_| doc_path.clone());
            if path_to_doc.insert(canon.clone(), doc_id).is_none() {
                restored += 1;
            }
            path_to_doc.insert(doc_path.clone(), doc_id);

            if data.active_doc.as_deref() == Some(canon.as_path())
                || data.active_doc.as_deref() == Some(doc_path.as_path())
            {
                active_doc_id = Some(doc_id);
            }
            let view_id = editor.tree.focus;
            if let Some(doc) = editor.document_mut(doc_id) {
                set_doc_cursor_for_view(doc, view_id, *line, *col);
            }
        }
    }

    if restored == 0 {
        anyhow::bail!("No existing files found in saved session");
    }

    // Reconstruct split layout tree if present
    if let Some(saved_layout) = &data.layout {
        if let Some(doc_snap) = saved_layout.to_doc_snapshot(&path_to_doc) {
            let old_views: Vec<_> = editor.tree.views().map(|(v, _)| v.id).collect();
            for vid in old_views {
                for doc in editor.documents_mut() {
                    doc.remove_view(vid);
                }
            }

            let gutters = editor.config().gutters.clone();
            let scrolloff = editor.config().scrolloff;
            let (focused_vid, created_leaves) =
                editor
                    .tree
                    .rebuild_from_snapshot(doc_snap, |(doc_id, line, col)| {
                        (View::new(doc_id, gutters.clone()), (doc_id, line, col))
                    });

            for (vid, (doc_id, line, col)) in created_leaves {
                if let Some(doc) = editor.document_mut(doc_id) {
                    set_doc_cursor_for_view(doc, vid, line, col);
                }
                if let (Some(view), Some(doc)) = (
                    editor.tree.try_get(vid).cloned(),
                    editor.document_mut(doc_id),
                ) {
                    view.ensure_cursor_in_view(doc, scrolloff);
                }
            }

            // Close any leftover unmodified scratch buffer not displayed in any split
            let scratch_ids: Vec<_> = editor
                .documents()
                .filter(|d| {
                    d.path().is_none()
                        && !d.is_modified()
                        && !editor.tree.views().any(|(v, _)| v.doc == d.id())
                })
                .map(|d| d.id())
                .collect();
            for sid in scratch_ids {
                let _ = editor.close_document(sid, true);
            }

            editor.focus(focused_vid);
            return Ok(restored);
        }
    }

    if let Some(doc_id) = active_doc_id {
        editor.switch(doc_id, Action::Replace);
    }

    Ok(restored)
}

/// Close current buffer without collapsing any split windows.
pub fn vim_buffer_close(cx: &mut Context) {
    vim_buffer_close_impl(cx, false);
}

/// Force-close current buffer without collapsing any split windows.
pub fn vim_buffer_close_force(cx: &mut Context) {
    vim_buffer_close_impl(cx, true);
}

fn vim_buffer_close_impl(cx: &mut Context, force: bool) {
    let cur_doc_id = view!(cx.editor).doc;
    if !force && cx.editor.document(cur_doc_id).is_some_and(|d| d.is_modified()) {
        cx.editor
            .set_error("Buffer has unsaved changes (use <Space>bD or :bd! to force close)");
        return;
    }

    let replacement_id = cx
        .editor
        .documents
        .keys()
        .copied()
        .find(|&id| id != cur_doc_id)
        .unwrap_or_else(|| cx.editor.new_file(Action::Load));

    let views_to_update: Vec<_> = cx
        .editor
        .tree
        .views()
        .filter(|(v, _)| v.doc == cur_doc_id)
        .map(|(v, _)| v.id)
        .collect();

    for vid in views_to_update {
        cx.editor.replace_document_in_view(vid, replacement_id);
    }

    match cx.editor.close_document(cur_doc_id, force) {
        Ok(()) => cx.editor.set_status("Closed buffer"),
        Err(helix_view::editor::CloseError::BufferModified(name)) => cx
            .editor
            .set_error(format!("Buffer '{name}' has unsaved changes")),
        Err(helix_view::editor::CloseError::DoesNotExist) => {
            cx.editor.set_error("Buffer does not exist")
        }
        Err(helix_view::editor::CloseError::SaveError(err)) => {
            cx.editor.set_error(format!("Save error: {err}"))
        }
    }
}

/// Close all other unmodified buffers while keeping the current buffer and split layout.
pub fn vim_buffer_close_others(cx: &mut Context) {
    let cur_doc_id = view!(cx.editor).doc;
    let other_ids: Vec<_> = cx
        .editor
        .documents
        .keys()
        .copied()
        .filter(|&id| id != cur_doc_id)
        .collect();

    let mut closed = 0usize;
    let mut skipped = 0usize;
    for id in other_ids {
        let views: Vec<_> = cx
            .editor
            .tree
            .views()
            .filter(|(v, _)| v.doc == id)
            .map(|(v, _)| v.id)
            .collect();
        if cx.editor.document(id).is_some_and(|d| d.is_modified()) {
            skipped += 1;
            continue;
        }
        for vid in views {
            cx.editor.replace_document_in_view(vid, cur_doc_id);
        }
        if cx.editor.close_document(id, false).is_ok() {
            closed += 1;
        }
    }

    if skipped > 0 {
        cx.editor.set_status(format!(
            "Closed {closed} buffer(s), skipped {skipped} modified buffer(s)"
        ));
    } else {
        cx.editor.set_status(format!("Closed {closed} other buffer(s)"));
    }
}

pub fn session_save_cmd(cx: &mut Context) {
    match save_session(cx.editor) {
        Ok(n) => cx.editor.set_status(format!("Saved session ({n} file(s))")),
        Err(err) => cx.editor.set_error(format!("Failed to save session: {err}")),
    }
}

pub fn session_restore_cmd(cx: &mut Context) {
    match restore_session(cx.editor, false) {
        Ok(n) => cx
            .editor
            .set_status(format!("Restored workspace session ({n} file(s))")),
        Err(err) => cx.editor.set_error(format!("{err}")),
    }
}

pub fn session_restore_last_cmd(cx: &mut Context) {
    match restore_session(cx.editor, true) {
        Ok(n) => cx
            .editor
            .set_status(format!("Restored last session ({n} file(s))")),
        Err(err) => cx.editor.set_error(format!("{err}")),
    }
}
