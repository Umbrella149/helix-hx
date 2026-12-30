use super::*;
use helix_core::{Position, Selection};
use helix_view::{editor::Action, Editor};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionDoc {
    pub path: PathBuf,
    pub line: usize,
    pub col: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionData {
    pub workspace: PathBuf,
    pub active_doc: Option<PathBuf>,
    pub documents: Vec<SessionDoc>,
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
        .and_then(|d| d.path().map(|p| p.to_path_buf()));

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
            .find(|(v, _)| v.doc == doc.id())
            .map(|(v, _)| {
                let cursor = doc.selection(v.id).primary().cursor(text);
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
    };

    let dir = sessions_dir();
    fs::create_dir_all(&dir)?;
    let json = serde_json::to_string_pretty(&data)?;
    fs::write(workspace_session_path(&workspace), &json)?;
    fs::write(last_session_path(), &json)?;
    Ok(count)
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

    let mut restored = 0usize;
    let mut active_doc_id = None;

    for (idx, sdoc) in data.documents.iter().enumerate() {
        if !sdoc.path.exists() {
            continue;
        }
        let action = if idx == 0 {
            Action::Replace
        } else {
            Action::Load
        };
        if let Ok(doc_id) = editor.open(&sdoc.path, action) {
            restored += 1;
            if data.active_doc.as_deref() == Some(sdoc.path.as_path()) {
                active_doc_id = Some(doc_id);
            }
            let view_id = editor.tree.focus;
            if let Some(doc) = editor.document_mut(doc_id) {
                let text = doc.text().slice(..);
                let row = sdoc.line.min(text.len_lines().saturating_sub(1));
                let line_start = text.line_to_char(row);
                let line_len = text.line(row).len_chars();
                let col = sdoc.col.min(line_len.saturating_sub(1));
                let pos = (line_start + col).min(text.len_chars());
                doc.set_selection(view_id, Selection::point(pos));
            }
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

    // Pick replacement doc so no split collapses when closing this buffer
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
        Err(helix_view::editor::CloseError::BufferModified(name)) => cx.editor.set_error(format!(
            "Buffer '{name}' has unsaved changes"
        )),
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
        // Point any view showing `id` to `cur_doc_id` before closing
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
