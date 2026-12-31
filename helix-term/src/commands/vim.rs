use super::*;
use helix_core::{
    graphemes::{
        next_grapheme_boundary, nth_next_grapheme_boundary, nth_prev_grapheme_boundary,
        prev_grapheme_boundary,
    },
    line_ending::line_end_char_index,
    movement::{self, Direction},
    textobject, Range, RopeSlice, Selection,
};
use helix_view::{
    document::Mode,
    editor::{LastVimEdit, VimEditOp, VimEditTarget, VisualKind},
    input::KeyEvent,
    keyboard::{KeyCode, KeyModifiers},
    Editor,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VimOperator {
    Delete,
    Change,
    Yank,
    Indent,
    Unindent,
    Format,
    Comment,
}

impl VimOperator {
    fn doubled_char(self) -> char {
        match self {
            Self::Delete => 'd',
            Self::Change => 'c',
            Self::Yank => 'y',
            Self::Indent => '>',
            Self::Unindent => '<',
            Self::Format => '=',
            Self::Comment => 'c',
        }
    }

    fn status_label(self) -> &'static str {
        match self {
            Self::Delete => "d",
            Self::Change => "c",
            Self::Yank => "y",
            Self::Indent => ">",
            Self::Unindent => "<",
            Self::Format => "=",
            Self::Comment => "gc",
        }
    }

    fn to_edit_op(self) -> Option<VimEditOp> {
        match self {
            Self::Delete => Some(VimEditOp::Delete),
            Self::Change => Some(VimEditOp::Change),
            Self::Yank => None,
            Self::Indent => Some(VimEditOp::Indent),
            Self::Unindent => Some(VimEditOp::Unindent),
            Self::Format => Some(VimEditOp::Format),
            Self::Comment => Some(VimEditOp::Comment),
        }
    }

    fn from_edit_op(op: VimEditOp) -> Self {
        match op {
            VimEditOp::Delete => Self::Delete,
            VimEditOp::Change => Self::Change,
            VimEditOp::Indent => Self::Indent,
            VimEditOp::Unindent => Self::Unindent,
            VimEditOp::Format => Self::Format,
            VimEditOp::Comment => Self::Comment,
        }
    }
}

fn record_vim_edit(editor: &mut Editor, edit: LastVimEdit) {
    if !editor.replaying_dot {
        editor.last_vim_edit = Some(edit);
    }
}

/// Collapse all selections to single-character cursors at their heads.
fn collapse_to_cursor(editor: &mut Editor) {
    let (view, doc) = current!(editor);
    let text = doc.text().slice(..);
    let selection = doc.selection(view.id).clone().transform(|range| {
        let head = range.cursor(text);
        let next = next_grapheme_boundary(text, head);
        if next > head {
            Range::new(head, next)
        } else {
            Range::point(head)
        }
    });
    doc.set_selection(view.id, selection);
}

/// Select `count` full lines starting from each cursor's line (linewise, including newline).
fn select_full_lines(editor: &mut Editor, count: usize, direction: Direction) {
    let (view, doc) = current!(editor);
    let text = doc.text().slice(..);
    let total_lines = text.len_lines().max(1);
    let selection = doc.selection(view.id).clone().transform(|range| {
        let cur_line = range.cursor_line(text);
        let (start_line, end_line) = match direction {
            Direction::Forward => {
                let end = (cur_line + count.saturating_sub(1)).min(total_lines - 1);
                (cur_line, end)
            }
            Direction::Backward => {
                let start = cur_line.saturating_sub(count.saturating_sub(1));
                (start, cur_line)
            }
        };
        let start = text.line_to_char(start_line);
        let end = if end_line + 1 < total_lines {
            text.line_to_char(end_line + 1)
        } else {
            text.len_chars()
        };
        Range::new(start, end)
    });
    doc.set_selection(view.id, selection);
}

/// Select `count` lines' inner content (preserving leading whitespace on the first line, excluding final newline).
fn select_lines_inner(editor: &mut Editor, count: usize) {
    let (view, doc) = current!(editor);
    let text = doc.text().slice(..);
    let total_lines = text.len_lines().max(1);
    let selection = doc.selection(view.id).clone().transform(|range| {
        let cur_line = range.cursor_line(text);
        let end_line = (cur_line + count.saturating_sub(1)).min(total_lines - 1);
        let line_slice = text.line(cur_line);
        let first_non_ws = line_slice
            .chars()
            .take_while(|c| *c == ' ' || *c == '\t')
            .count();
        let start = text.line_to_char(cur_line) + first_non_ws;
        let end_line_start = text.line_to_char(end_line);
        let end_line_slice = text.line(end_line);
        let end_len = end_line_slice.len_chars();
        let trim_nl = if end_len > 0 && end_line_slice.char(end_len - 1) == '\n' {
            if end_len > 1 && end_line_slice.char(end_len - 2) == '\r' {
                2
            } else {
                1
            }
        } else {
            0
        };
        let end = (end_line_start + end_len - trim_nl).max(start);
        Range::new(start, end)
    });
    doc.set_selection(view.id, selection);
}

fn apply_operator_with_record(
    cx: &mut Context,
    op: VimOperator,
    target: VimEditTarget,
    count: usize,
    saved_selection: Option<Selection>,
) {
    if let Some(edit_op) = op.to_edit_op() {
        if edit_op == VimEditOp::Change && !cx.editor.replaying_dot {
            cx.editor.reset_insert_recorder = true;
        }
        record_vim_edit(
            cx.editor,
            LastVimEdit::Operator {
                op: edit_op,
                target,
                count,
            },
        );
    }
    apply_operator(cx, op, saved_selection);
}

fn apply_operator(cx: &mut Context, op: VimOperator, saved_selection: Option<Selection>) {
    match op {
        VimOperator::Delete => {
            delete_selection(cx);
            collapse_to_cursor(cx.editor);
        }
        VimOperator::Change => {
            change_selection(cx);
        }
        VimOperator::Yank => {
            yank(cx);
            if let Some(sel) = saved_selection {
                let (view, doc) = current!(cx.editor);
                doc.set_selection(view.id, sel);
            } else {
                collapse_to_cursor(cx.editor);
            }
        }
        VimOperator::Indent => {
            indent(cx);
            collapse_to_cursor(cx.editor);
        }
        VimOperator::Unindent => {
            unindent(cx);
            collapse_to_cursor(cx.editor);
        }
        VimOperator::Format => {
            format_selections(cx);
            collapse_to_cursor(cx.editor);
        }
        VimOperator::Comment => {
            toggle_comments(cx);
            collapse_to_cursor(cx.editor);
        }
    }
}

fn apply_textobject_operator(
    cx: &mut Context,
    op: VimOperator,
    objtype: textobject::TextObject,
    ch: char,
    count: usize,
    saved_selection: Selection,
) {
    let mapped_ch = match ch {
        'b' => '(',
        'B' => '{',
        other => other,
    };

    let (view, doc) = current!(cx.editor);
    let loader = cx.editor.syn_loader.load();
    let text = doc.text().slice(..);

    let textobject_treesitter = |obj_name: &str, range: Range| -> Range {
        let Some(syntax) = doc.syntax() else {
            return range;
        };
        textobject::textobject_treesitter(text, range, objtype, obj_name, syntax, &loader, count)
    };

    let mut matched = false;
    let selection = doc.selection(view.id).clone().transform(|range| {
        let new_range = match mapped_ch {
            'w' => textobject::textobject_word(text, range, objtype, count, false),
            'W' => textobject::textobject_word(text, range, objtype, count, true),
            'f' => textobject_treesitter("function", range),
            'c' | 't' => textobject_treesitter("class", range),
            'a' => textobject_treesitter("parameter", range),
            'p' => textobject::textobject_paragraph(text, range, objtype, count),
            'm' => textobject::textobject_pair_surround_closest(
                doc.syntax(),
                text,
                range,
                objtype,
                count,
            ),
            c if !c.is_ascii_alphanumeric() => {
                textobject::textobject_pair_surround(doc.syntax(), text, range, objtype, c, count)
            }
            _ => return range,
        };
        matched = true;
        new_range
    });

    if matched {
        doc.set_selection(view.id, selection);
        let inside = objtype == textobject::TextObject::Inside;
        apply_operator_with_record(
            cx,
            op,
            VimEditTarget::TextObject { inside, ch },
            count,
            Some(saved_selection),
        );
    }
}

fn find_char_on_line(
    text: helix_core::RopeSlice,
    cursor: usize,
    target: char,
    direction: Direction,
    inclusive: bool,
    count: usize,
) -> Option<usize> {
    let line_idx = text.char_to_line(cursor);
    let line_start = text.line_to_char(line_idx);
    let line_slice = text.line(line_idx);
    let line_len = line_slice.len_chars();
    let line_end = line_start + line_len;

    let mut remaining = count;
    match direction {
        Direction::Forward => {
            let mut pos = next_grapheme_boundary(text, cursor);
            while pos < line_end {
                let c = text.char(pos);
                if c == '\n' || c == '\r' {
                    break;
                }
                if c == target {
                    remaining -= 1;
                    if remaining == 0 {
                        return Some(if inclusive {
                            next_grapheme_boundary(text, pos)
                        } else {
                            pos
                        });
                    }
                }
                pos = next_grapheme_boundary(text, pos);
            }
            None
        }
        Direction::Backward => {
            let mut pos = cursor;
            while pos > line_start {
                pos = prev_grapheme_boundary(text, pos);
                if text.char(pos) == target {
                    remaining -= 1;
                    if remaining == 0 {
                        return Some(if inclusive {
                            pos
                        } else {
                            next_grapheme_boundary(text, pos)
                        });
                    }
                }
            }
            None
        }
    }
}

fn start_operator_pending(
    cx: &mut Context,
    op: VimOperator,
    outer_count: Option<usize>,
    inner_count: Option<usize>,
) {
    cx.editor
        .set_status(format!("-- OPERATOR ({}) --", op.status_label()));
    cx.on_next_key(move |cx, event| {
        handle_operator_key(cx, op, outer_count, inner_count, event);
    });
}

fn handle_operator_key(
    cx: &mut Context,
    op: VimOperator,
    outer_count: Option<usize>,
    inner_count: Option<usize>,
    event: KeyEvent,
) {
    if matches!(event.code, KeyCode::Esc) {
        cx.editor.status_msg = None;
        return;
    }

    let Some(ch) = event.char() else {
        cx.editor.status_msg = None;
        return;
    };

    // Support inner counts like `d2w`, `y3j`, `c2i"`
    if ch.is_ascii_digit() && (ch != '0' || inner_count.is_some()) {
        let digit = ch.to_digit(10).unwrap() as usize;
        let next_inner = inner_count.unwrap_or(0).saturating_mul(10) + digit;
        if next_inner <= 100_000 {
            start_operator_pending(cx, op, outer_count, Some(next_inner));
            return;
        }
    }

    cx.editor.status_msg = None;
    let total_count = outer_count.unwrap_or(1).saturating_mul(inner_count.unwrap_or(1));
    let saved_selection = {
        let (view, doc) = current!(cx.editor);
        doc.selection(view.id).clone()
    };

    // 1. Doubled operator: dd, yy, cc, >>, <<, ==, gcc
    if ch == op.doubled_char() {
        match op {
            VimOperator::Change => select_lines_inner(cx.editor, total_count),
            _ => select_full_lines(cx.editor, total_count, Direction::Forward),
        }
        apply_operator_with_record(
            cx,
            op,
            VimEditTarget::DoubledLine,
            total_count,
            Some(saved_selection),
        );
        return;
    }

    // 2. Text objects: i<obj> / a<obj>
    if ch == 'i' || ch == 'a' {
        let objtype = if ch == 'i' {
            textobject::TextObject::Inside
        } else {
            textobject::TextObject::Around
        };
        cx.on_next_key(move |cx, obj_event| {
            if let Some(obj_ch) = obj_event.char() {
                apply_textobject_operator(cx, op, objtype, obj_ch, total_count, saved_selection);
            }
        });
        return;
    }

    // 3. Find/till char motions: f/t/F/T + <char>
    if matches!(ch, 'f' | 't' | 'F' | 'T') {
        let direction = if ch == 'f' || ch == 't' {
            Direction::Forward
        } else {
            Direction::Backward
        };
        let inclusive = ch == 'f' || ch == 'F';
        cx.on_next_key(move |cx, target_event| {
            let Some(target) = target_event.char() else {
                return;
            };
            let mut found_any = false;
            {
                let (view, doc) = current!(cx.editor);
                let text = doc.text().slice(..);
                let selection = doc.selection(view.id).clone().transform(|range| {
                    let head = range.cursor(text);
                    if let Some(dest) =
                        find_char_on_line(text, head, target, direction, inclusive, total_count)
                    {
                        found_any = true;
                        match direction {
                            Direction::Forward => Range::new(head, dest),
                            Direction::Backward => Range::new(dest, head),
                        }
                    } else {
                        range
                    }
                });
                if found_any {
                    doc.set_selection(view.id, selection);
                }
            }
            if found_any {
                apply_operator_with_record(
                    cx,
                    op,
                    VimEditTarget::FindChar { kind: ch, target },
                    total_count,
                    Some(saved_selection),
                );
            }
        });
        return;
    }

    // 4. `g` prefix motions in operator-pending (gg -> to start of file)
    if ch == 'g' {
        cx.on_next_key(move |cx, g_event| {
            if g_event.char() == Some('g') {
                let (view, doc) = current!(cx.editor);
                let text = doc.text().slice(..);
                let total_lines = text.len_lines().max(1);
                let selection = doc.selection(view.id).clone().transform(|range| {
                    let cur_line = range.cursor_line(text);
                    let end = if cur_line + 1 < total_lines {
                        text.line_to_char(cur_line + 1)
                    } else {
                        text.len_chars()
                    };
                    Range::new(0, end)
                });
                doc.set_selection(view.id, selection);
                apply_operator_with_record(
                    cx,
                    op,
                    VimEditTarget::GotoStart,
                    total_count,
                    Some(saved_selection),
                );
            }
        });
        return;
    }

    // 5. Standard single-key motions
    let applied = match ch {
        'w' => {
            let (view, doc) = current!(cx.editor);
            let text = doc.text().slice(..);
            let selection = doc.selection(view.id).clone().transform(|range| {
                let start = range.cursor(text);
                // Vim special case: `cw` does not eat trailing whitespace (behaves like `ce`)
                if op == VimOperator::Change {
                    let end_range = movement::move_next_word_end(
                        text,
                        Range::point(start),
                        total_count,
                    );
                    Range::new(start, end_range.to())
                } else {
                    let moved = movement::move_next_word_start(
                        text,
                        Range::point(start),
                        total_count,
                    );
                    Range::new(start, moved.to().max(start))
                }
            });
            doc.set_selection(view.id, selection);
            true
        }
        'W' => {
            let (view, doc) = current!(cx.editor);
            let text = doc.text().slice(..);
            let selection = doc.selection(view.id).clone().transform(|range| {
                let start = range.cursor(text);
                if op == VimOperator::Change {
                    let end_range = movement::move_next_long_word_end(
                        text,
                        Range::point(start),
                        total_count,
                    );
                    Range::new(start, end_range.to())
                } else {
                    let moved = movement::move_next_long_word_start(
                        text,
                        Range::point(start),
                        total_count,
                    );
                    Range::new(start, moved.to().max(start))
                }
            });
            doc.set_selection(view.id, selection);
            true
        }
        'e' => {
            let (view, doc) = current!(cx.editor);
            let text = doc.text().slice(..);
            let selection = doc.selection(view.id).clone().transform(|range| {
                let start = range.cursor(text);
                let moved =
                    movement::move_next_word_end(text, Range::point(start), total_count);
                Range::new(start, moved.to())
            });
            doc.set_selection(view.id, selection);
            true
        }
        'E' => {
            let (view, doc) = current!(cx.editor);
            let text = doc.text().slice(..);
            let selection = doc.selection(view.id).clone().transform(|range| {
                let start = range.cursor(text);
                let moved =
                    movement::move_next_long_word_end(text, Range::point(start), total_count);
                Range::new(start, moved.to())
            });
            doc.set_selection(view.id, selection);
            true
        }
        'b' => {
            let (view, doc) = current!(cx.editor);
            let text = doc.text().slice(..);
            let selection = doc.selection(view.id).clone().transform(|range| {
                let start = range.cursor(text);
                let moved =
                    movement::move_prev_word_start(text, Range::point(start), total_count);
                Range::new(moved.from(), start)
            });
            doc.set_selection(view.id, selection);
            true
        }
        'B' => {
            let (view, doc) = current!(cx.editor);
            let text = doc.text().slice(..);
            let selection = doc.selection(view.id).clone().transform(|range| {
                let start = range.cursor(text);
                let moved =
                    movement::move_prev_long_word_start(text, Range::point(start), total_count);
                Range::new(moved.from(), start)
            });
            doc.set_selection(view.id, selection);
            true
        }
        'h' => {
            let (view, doc) = current!(cx.editor);
            let text = doc.text().slice(..);
            let selection = doc.selection(view.id).clone().transform(|range| {
                let start = range.cursor(text);
                let mut pos = start;
                for _ in 0..total_count {
                    pos = prev_grapheme_boundary(text, pos);
                }
                Range::new(pos, start)
            });
            doc.set_selection(view.id, selection);
            true
        }
        'l' => {
            let (view, doc) = current!(cx.editor);
            let text = doc.text().slice(..);
            let selection = doc.selection(view.id).clone().transform(|range| {
                let start = range.cursor(text);
                let mut pos = start;
                for _ in 0..total_count {
                    pos = next_grapheme_boundary(text, pos);
                }
                Range::new(start, pos)
            });
            doc.set_selection(view.id, selection);
            true
        }
        'j' => {
            // Linewise down: current line + total_count lines below
            select_full_lines(cx.editor, total_count + 1, Direction::Forward);
            true
        }
        'k' => {
            // Linewise up: current line + total_count lines above
            select_full_lines(cx.editor, total_count + 1, Direction::Backward);
            true
        }
        '0' => {
            let (view, doc) = current!(cx.editor);
            let text = doc.text().slice(..);
            let selection = doc.selection(view.id).clone().transform(|range| {
                let head = range.cursor(text);
                let line_start = text.line_to_char(text.char_to_line(head));
                Range::new(line_start, head)
            });
            doc.set_selection(view.id, selection);
            true
        }
        '^' => {
            let (view, doc) = current!(cx.editor);
            let text = doc.text().slice(..);
            let selection = doc.selection(view.id).clone().transform(|range| {
                let head = range.cursor(text);
                let line_idx = text.char_to_line(head);
                let line_start = text.line_to_char(line_idx);
                let first_non_ws = text
                    .line(line_idx)
                    .chars()
                    .take_while(|c| *c == ' ' || *c == '\t')
                    .count();
                let target = line_start + first_non_ws;
                if target <= head {
                    Range::new(target, head)
                } else {
                    Range::new(head, target)
                }
            });
            doc.set_selection(view.id, selection);
            true
        }
        '$' => {
            let (view, doc) = current!(cx.editor);
            let text = doc.text().slice(..);
            let selection = doc.selection(view.id).clone().transform(|range| {
                let head = range.cursor(text);
                let line_idx = text.char_to_line(head);
                let line_start = text.line_to_char(line_idx);
                let line_slice = text.line(line_idx);
                let len = line_slice.len_chars();
                let trim_nl = if len > 0 && line_slice.char(len - 1) == '\n' {
                    if len > 1 && line_slice.char(len - 2) == '\r' {
                        2
                    } else {
                        1
                    }
                } else {
                    0
                };
                let end = (line_start + len - trim_nl).max(head);
                Range::new(head, end)
            });
            doc.set_selection(view.id, selection);
            true
        }
        'G' => {
            let (view, doc) = current!(cx.editor);
            let text = doc.text().slice(..);
            let selection = doc.selection(view.id).clone().transform(|range| {
                let cur_line = range.cursor_line(text);
                let start = text.line_to_char(cur_line);
                Range::new(start, text.len_chars())
            });
            doc.set_selection(view.id, selection);
            true
        }
        '%' => {
            let (view, doc) = current!(cx.editor);
            let start_pos = doc.selection(view.id).primary().cursor(doc.text().slice(..));
            match_brackets(cx);
            let (view, doc) = current!(cx.editor);
            let text = doc.text().slice(..);
            let end_pos = doc.selection(view.id).primary().cursor(text);
            if end_pos != start_pos {
                let (from, to) = if end_pos > start_pos {
                    (start_pos, next_grapheme_boundary(text, end_pos))
                } else {
                    (end_pos, next_grapheme_boundary(text, start_pos))
                };
                doc.set_selection(view.id, Selection::single(from, to));
                true
            } else {
                false
            }
        }
        _ => false,
    };

    if applied {
        apply_operator_with_record(
            cx,
            op,
            VimEditTarget::Motion(ch),
            total_count,
            Some(saved_selection),
        );
    }
}

// --- Public command entry points ---

pub fn vim_operator_delete(cx: &mut Context) {
    let count = cx.count.map(|c| c.get());
    start_operator_pending(cx, VimOperator::Delete, count, None);
}

pub fn vim_operator_change(cx: &mut Context) {
    let count = cx.count.map(|c| c.get());
    start_operator_pending(cx, VimOperator::Change, count, None);
}

pub fn vim_operator_yank(cx: &mut Context) {
    let count = cx.count.map(|c| c.get());
    start_operator_pending(cx, VimOperator::Yank, count, None);
}

pub fn vim_operator_indent(cx: &mut Context) {
    let count = cx.count.map(|c| c.get());
    start_operator_pending(cx, VimOperator::Indent, count, None);
}

pub fn vim_operator_unindent(cx: &mut Context) {
    let count = cx.count.map(|c| c.get());
    start_operator_pending(cx, VimOperator::Unindent, count, None);
}

pub fn vim_operator_format(cx: &mut Context) {
    let count = cx.count.map(|c| c.get());
    start_operator_pending(cx, VimOperator::Format, count, None);
}

pub fn vim_operator_comment(cx: &mut Context) {
    let count = cx.count.map(|c| c.get());
    start_operator_pending(cx, VimOperator::Comment, count, None);
}

// --- Vim Normal mode motions (single-char cursor) ---

/// Collapse forward word-start motions (`w` / `W`) directly onto `range.to()` (the start of the next word),
/// matching Vim's `w`/`W` cursor placement rather than Helix's trailing-whitespace selection end.
fn collapse_to_next_word_start(editor: &mut Editor) {
    let (view, doc) = current!(editor);
    let text = doc.text().slice(..);
    let len = text.len_chars();
    let selection = doc.selection(view.id).clone().transform(|range| {
        let target = range.to().min(len);
        let pos = if target == len && len > 0 {
            prev_grapheme_boundary(text, len)
        } else {
            target
        };
        let next = next_grapheme_boundary(text, pos);
        if next > pos {
            Range::new(pos, next)
        } else {
            Range::point(pos)
        }
    });
    doc.set_selection(view.id, selection);
}

/// Clamp a character index to the valid Vim Normal/Visual cursor range `[line_start, last_char]`
/// of its line, never landing on the trailing newline (`\n` / `\r\n`).
/// On an empty line or empty file, returns `line_start`.
fn clamp_cursor_to_line(text: RopeSlice, pos: usize) -> usize {
    if text.len_chars() == 0 {
        return 0;
    }
    let pos = pos.min(text.len_chars());
    let line = text.char_to_line(pos);
    let line_start = text.line_to_char(line);
    let line_end = line_end_char_index(&text, line);
    let max_pos = if line_end > line_start {
        prev_grapheme_boundary(text, line_end).max(line_start)
    } else {
        line_start
    };
    pos.clamp(line_start, max_pos)
}

fn vim_move_horizontally_in_line(
    text: RopeSlice,
    range: Range,
    dir: Direction,
    count: usize,
    behaviour: Movement,
) -> Range {
    if text.len_chars() == 0 {
        return range;
    }
    let pos = range.cursor(text).min(text.len_chars());
    let line = text.char_to_line(pos);
    let line_start = text.line_to_char(line);
    let line_end = line_end_char_index(&text, line);
    let max_pos = if line_end > line_start {
        prev_grapheme_boundary(text, line_end).max(line_start)
    } else {
        line_start
    };
    let clamped_pos = pos.clamp(line_start, max_pos);
    let new_pos = match dir {
        Direction::Forward => nth_next_grapheme_boundary(text, clamped_pos, count).min(max_pos),
        Direction::Backward => {
            nth_prev_grapheme_boundary(text, clamped_pos, count).max(line_start)
        }
    };
    range.put_cursor(text, new_pos, behaviour == Movement::Extend)
}

fn vim_clamp_vertical_range(text: RopeSlice, mut range: Range, behaviour: Movement) -> Range {
    let saved_old_visual_pos = range.old_visual_position;
    let cur = range.cursor(text);
    let clamped = clamp_cursor_to_line(text, cur);
    if clamped != cur {
        range = range.put_cursor(text, clamped, behaviour == Movement::Extend);
        range.old_visual_position = saved_old_visual_pos;
    }
    range
}

fn vim_move_horizontal_impl(cx: &mut Context, dir: Direction, behaviour: Movement) {
    let count = cx.count();
    let (view, doc) = current!(cx.editor);
    let text = doc.text().slice(..);
    let selection = doc.selection(view.id).clone().transform(|range| {
        vim_move_horizontally_in_line(text, range, dir, count, behaviour)
    });
    doc.set_selection(view.id, selection);
}

fn vim_move_vertical_visual_impl(cx: &mut Context, dir: Direction, behaviour: Movement) {
    let count = cx.count();
    let should_clamp = cx.editor.mode != Mode::Insert;
    let (view, doc) = current!(cx.editor);
    let text = doc.text().slice(..);
    let text_fmt = doc.text_format(view.inner_area(doc).width, None);
    let mut annotations = view.text_annotations(doc, None);

    let selection = doc.selection(view.id).clone().transform(|range| {
        let moved = move_vertically_visual(
            text,
            range,
            dir,
            count,
            behaviour,
            &text_fmt,
            &mut annotations,
        );
        if should_clamp {
            vim_clamp_vertical_range(text, moved, behaviour)
        } else {
            moved
        }
    });
    drop(annotations);
    doc.set_selection(view.id, selection);
}

pub fn vim_move_char_left(cx: &mut Context) {
    vim_move_horizontal_impl(cx, Direction::Backward, Movement::Move);
}

pub fn vim_move_char_right(cx: &mut Context) {
    vim_move_horizontal_impl(cx, Direction::Forward, Movement::Move);
}

pub fn vim_move_visual_line_up(cx: &mut Context) {
    vim_move_vertical_visual_impl(cx, Direction::Backward, Movement::Move);
}

pub fn vim_move_visual_line_down(cx: &mut Context) {
    vim_move_vertical_visual_impl(cx, Direction::Forward, Movement::Move);
}

pub fn vim_extend_char_left(cx: &mut Context) {
    vim_move_horizontal_impl(cx, Direction::Backward, Movement::Extend);
}

pub fn vim_extend_char_right(cx: &mut Context) {
    vim_move_horizontal_impl(cx, Direction::Forward, Movement::Extend);
}

pub fn vim_extend_visual_line_up(cx: &mut Context) {
    vim_move_vertical_visual_impl(cx, Direction::Backward, Movement::Extend);
}

pub fn vim_extend_visual_line_down(cx: &mut Context) {
    vim_move_vertical_visual_impl(cx, Direction::Forward, Movement::Extend);
}

pub fn vim_move_next_word_start(cx: &mut Context) {
    move_next_word_start(cx);
    collapse_to_next_word_start(cx.editor);
}

pub fn vim_move_prev_word_start(cx: &mut Context) {
    move_prev_word_start(cx);
    collapse_to_cursor(cx.editor);
}

pub fn vim_move_next_word_end(cx: &mut Context) {
    move_next_word_end(cx);
    collapse_to_cursor(cx.editor);
}

pub fn vim_move_next_long_word_start(cx: &mut Context) {
    move_next_long_word_start(cx);
    collapse_to_next_word_start(cx.editor);
}

pub fn vim_move_prev_long_word_start(cx: &mut Context) {
    move_prev_long_word_start(cx);
    collapse_to_cursor(cx.editor);
}

pub fn vim_move_next_long_word_end(cx: &mut Context) {
    move_next_long_word_end(cx);
    collapse_to_cursor(cx.editor);
}

pub fn vim_goto_line_or_eof(cx: &mut Context) {
    if cx.count.is_some() {
        goto_line(cx);
    } else {
        goto_last_line(cx);
    }
    collapse_to_cursor(cx.editor);
}

pub fn vim_goto_line_or_sof(cx: &mut Context) {
    if cx.count.is_some() {
        goto_line(cx);
    } else {
        goto_file_start(cx);
    }
    collapse_to_cursor(cx.editor);
}

// --- Vim single-key edit shortcuts ---

pub fn vim_delete_char(cx: &mut Context) {
    let count = cx.count();
    record_vim_edit(cx.editor, LastVimEdit::DeleteChar { count });
    {
        let (view, doc) = current!(cx.editor);
        let text = doc.text().slice(..);
        let selection = doc.selection(view.id).clone().transform(|range| {
            let start = range.cursor(text);
            let mut end = start;
            for _ in 0..count {
                if end < text.len_chars() && text.char(end) != '\n' {
                    end = next_grapheme_boundary(text, end);
                } else {
                    break;
                }
            }
            Range::new(start, end)
        });
        doc.set_selection(view.id, selection);
    }
    delete_selection_noyank(cx);
    collapse_to_cursor(cx.editor);
}

pub fn vim_delete_char_before(cx: &mut Context) {
    let count = cx.count();
    record_vim_edit(cx.editor, LastVimEdit::DeleteCharBefore { count });
    let mut has_chars = false;
    {
        let (view, doc) = current!(cx.editor);
        let text = doc.text().slice(..);
        let selection = doc.selection(view.id).clone().transform(|range| {
            let end = range.cursor(text);
            let line_start = text.line_to_char(text.char_to_line(end));
            let mut start = end;
            for _ in 0..count {
                if start > line_start {
                    start = prev_grapheme_boundary(text, start);
                } else {
                    break;
                }
            }
            if start < end {
                has_chars = true;
            }
            Range::new(start, end)
        });
        if has_chars {
            doc.set_selection(view.id, selection);
        }
    }
    if has_chars {
        delete_selection_noyank(cx);
        collapse_to_cursor(cx.editor);
    }
}

pub fn vim_replace_char(cx: &mut Context) {
    let count = cx.count();
    cx.on_next_key(move |cx, event| {
        let ch = match event.code {
            KeyCode::Char(c) => c,
            KeyCode::Enter => '\n',
            KeyCode::Tab => '\t',
            _ => return,
        };
        apply_replace_char(cx, ch, count);
    });
}

fn apply_replace_char(cx: &mut Context, ch: char, count: usize) {
    record_vim_edit(cx.editor, LastVimEdit::ReplaceChar { ch, count });
    let (view, doc) = current!(cx.editor);
    let text = doc.text().slice(..);
    let mut changes: Vec<(usize, usize, Option<Tendril>)> = Vec::new();
    let mut valid = true;

    for range in doc.selection(view.id).iter() {
        let start = range.cursor(text);
        let mut end = start;
        let mut matched = 0;
        while matched < count && end < text.len_chars() && !matches!(text.char(end), '\n' | '\r') {
            end = next_grapheme_boundary(text, end);
            matched += 1;
        }
        if matched < count {
            valid = false;
            break;
        }
        let replacement: String = std::iter::repeat(ch).take(count).collect();
        changes.push((start, end, Some(Tendril::from(replacement))));
    }

    if valid && !changes.is_empty() {
        let tx = Transaction::change(doc.text(), changes.into_iter());
        doc.apply(&tx, view.id);
        collapse_to_cursor(cx.editor);
    }
}

pub fn vim_switch_case(cx: &mut Context) {
    let count = cx.count();
    record_vim_edit(cx.editor, LastVimEdit::SwitchCase { count });
    {
        let (view, doc) = current!(cx.editor);
        let text = doc.text().slice(..);
        let sel = doc.selection(view.id).clone().transform(|range| {
            let start = range.cursor(text);
            let mut end = start;
            for _ in 0..count {
                if end < text.len_chars() && !matches!(text.char(end), '\n' | '\r') {
                    end = next_grapheme_boundary(text, end);
                } else {
                    break;
                }
            }
            if end > start {
                Range::new(start, end)
            } else {
                range
            }
        });
        doc.set_selection(view.id, sel);
    }
    switch_case(cx);
    let (view, doc) = current!(cx.editor);
    let text = doc.text().slice(..);
    let sel = doc.selection(view.id).clone().transform(|range| {
        let end = range.to().min(text.len_chars());
        let line_idx = text.char_to_line(range.from().min(text.len_chars()));
        let line_end = text.line_to_char(line_idx) + line_len_without_newline(text.line(line_idx));
        let pos = if end < line_end {
            end
        } else {
            line_end.saturating_sub(1).max(text.line_to_char(line_idx))
        };
        let next = next_grapheme_boundary(text, pos);
        if next > pos {
            Range::new(pos, next)
        } else {
            Range::point(pos)
        }
    });
    doc.set_selection(view.id, sel);
}

pub fn vim_join_lines(cx: &mut Context) {
    let count = cx.count();
    record_vim_edit(cx.editor, LastVimEdit::JoinLines { count });
    cx.count = std::num::NonZeroUsize::new(count);
    join_selections(cx);
    collapse_to_cursor(cx.editor);
}

// --- Vim clipboard-isolated paste (`p` / `P`) with cursor at end of pasted text ---

pub fn vim_paste_after(cx: &mut Context) {
    let reg = cx
        .register
        .unwrap_or(cx.editor.config().default_yank_register);
    let count = cx.count();
    vim_paste_impl(cx, false, reg, count);
}

pub fn vim_paste_before(cx: &mut Context) {
    let reg = cx
        .register
        .unwrap_or(cx.editor.config().default_yank_register);
    let count = cx.count();
    vim_paste_impl(cx, true, reg, count);
}

fn vim_paste_impl(cx: &mut Context, before: bool, register: char, count: usize) {
    let Some(reg_vals) = cx.editor.registers.read(register, cx.editor) else {
        return;
    };
    let values: Vec<String> = reg_vals.map(|v| v.to_string()).collect();
    if values.is_empty() {
        return;
    }

    if cx.editor.mode == Mode::Select {
        let (view, doc) = current!(cx.editor);
        let line_ending = doc.line_ending.as_str().to_string();
        let is_linewise_sel = matches!(cx.editor.visual_kind, VisualKind::Line { .. });
        let sel = doc.selection(view.id).clone();

        let map_val = |raw: &str| -> String {
            let normalized = super::LINE_ENDING_REGEX.replace_all(raw, line_ending.as_str());
            let mut out = normalized.repeat(count);
            if is_linewise_sel && !out.ends_with('\n') {
                out.push_str(&line_ending);
            }
            out
        };

        let last_mapped = map_val(values.last().unwrap());
        let mut iter = values
            .iter()
            .map(|v| map_val(v))
            .chain(std::iter::repeat(last_mapped));

        let mut offset: isize = 0;
        let mut last_end_pos = 0usize;
        let primary_idx = sel.primary_index();
        let mut changes = Vec::with_capacity(sel.len());

        for (idx, range) in sel.iter().enumerate() {
            let from = range.from();
            let to = range.to();
            let val = iter.next().unwrap();
            let val_chars = val.chars().count();
            let new_start = (from as isize + offset).max(0) as usize;
            let mut content_end = new_start + val_chars;
            if val.ends_with("\r\n") {
                content_end = content_end.saturating_sub(2);
            } else if val.ends_with('\n') || val.ends_with('\r') {
                content_end = content_end.saturating_sub(1);
            }
            let cursor_target = if content_end > new_start {
                content_end - 1
            } else {
                new_start
            };
            if idx == primary_idx {
                last_end_pos = cursor_target;
            }
            let removed = to.saturating_sub(from) as isize;
            offset += val_chars as isize - removed;
            changes.push((from, to, Some(Tendril::from(val))));
        }

        let tx = Transaction::change(doc.text(), changes.into_iter());
        doc.apply(&tx, view.id);
        doc.append_changes_to_history(view);
        cx.editor.enter_normal_mode();

        let (view, doc) = current!(cx.editor);
        let text = doc.text().slice(..);
        let pos =
            graphemes::ensure_grapheme_boundary_prev(text, last_end_pos.min(text.len_chars()));
        let next = next_grapheme_boundary(text, pos);
        let range = if next > pos {
            Range::new(pos, next)
        } else {
            Range::point(pos)
        };
        doc.set_selection(view.id, Selection::single(range.anchor, range.head));
        return;
    }

    record_vim_edit(
        cx.editor,
        LastVimEdit::Paste {
            before,
            register,
            count,
        },
    );

    let (view, doc) = current!(cx.editor);
    let line_ending = doc.line_ending.as_str().to_string();
    let linewise = values
        .iter()
        .any(|v| helix_core::line_ending::get_line_ending_of_str(v).is_some());

    let map_val = |raw: &str| -> String {
        let normalized = super::LINE_ENDING_REGEX.replace_all(raw, line_ending.as_str());
        normalized.repeat(count)
    };
    let last_mapped = map_val(values.last().unwrap());
    let mut iter = values
        .iter()
        .map(|v| map_val(v))
        .chain(std::iter::repeat(last_mapped));

    let text = doc.text().slice(..);
    let sel = doc.selection(view.id).clone();
    let total_lines = text.len_lines();
    let mut offset = 0usize;
    let mut new_ranges: SmallVec<[Range; 1]> = SmallVec::with_capacity(sel.len());
    let mut changes = Vec::with_capacity(sel.len());

    for range in sel.iter() {
        let mut val = iter.next().unwrap();
        let cur = range.cursor(text);
        let pos = match (before, linewise) {
            (true, true) => text.line_to_char(text.char_to_line(cur)),
            (false, true) => {
                let cur_line = text.char_to_line(cur);
                let line_slice = text.line(cur_line);
                let has_nl = line_slice.len_chars() > 0
                    && line_slice.char(line_slice.len_chars() - 1) == '\n';
                if !has_nl {
                    if val.ends_with(&line_ending) {
                        val.truncate(val.len() - line_ending.len());
                    }
                    val.insert_str(0, &line_ending);
                    text.len_chars()
                } else {
                    text.line_to_char((cur_line + 1).min(total_lines))
                }
            }
            (true, false) => cur,
            (false, false) => {
                if cur < text.len_chars() && !matches!(text.char(cur), '\n' | '\r') {
                    next_grapheme_boundary(text, cur)
                } else {
                    cur
                }
            }
        };

        let val_chars = val.chars().count();
        let new_start = pos + offset;
        let mut content_end = new_start + val_chars;
        if val.ends_with("\r\n") {
            content_end = content_end.saturating_sub(2);
        } else if val.ends_with('\n') || val.ends_with('\r') {
            content_end = content_end.saturating_sub(1);
        }
        let end_char = if content_end > new_start {
            content_end - 1
        } else {
            new_start
        };
        new_ranges.push(Range::point(end_char));
        offset += val_chars;
        changes.push((pos, pos, Some(Tendril::from(val))));
    }

    let tx = Transaction::change(doc.text(), changes.into_iter());
    doc.apply(&tx, view.id);
    let new_text = doc.text().slice(..);
    let final_ranges = new_ranges
        .into_iter()
        .map(|r| {
            let p = graphemes::ensure_grapheme_boundary_prev(
                new_text,
                r.head.min(new_text.len_chars()),
            );
            let next = next_grapheme_boundary(new_text, p);
            if next > p {
                Range::new(p, next)
            } else {
                Range::point(p)
            }
        })
        .collect();
    doc.set_selection(view.id, Selection::new(final_ranges, sel.primary_index()));
    doc.append_changes_to_history(view);
}

pub fn replay_vim_edit(
    cx: &mut Context,
    edit: &LastVimEdit,
    override_count: Option<usize>,
) -> bool {
    match *edit {
        LastVimEdit::InsertSession => false,
        LastVimEdit::Operator { op, target, count } => {
            let effective_count = override_count.unwrap_or(count);
            let vim_op = VimOperator::from_edit_op(op);
            let saved_selection = {
                let (view, doc) = current_ref!(cx.editor);
                doc.selection(view.id).clone()
            };
            match target {
                VimEditTarget::DoubledLine => {
                    match vim_op {
                        VimOperator::Change => select_lines_inner(cx.editor, effective_count),
                        _ => select_full_lines(cx.editor, effective_count, Direction::Forward),
                    }
                    apply_operator(cx, vim_op, Some(saved_selection));
                }
                VimEditTarget::TextObject { inside, ch } => {
                    let objtype = if inside {
                        textobject::TextObject::Inside
                    } else {
                        textobject::TextObject::Around
                    };
                    apply_textobject_operator(
                        cx,
                        vim_op,
                        objtype,
                        ch,
                        effective_count,
                        saved_selection,
                    );
                }
                VimEditTarget::FindChar { kind, target } => {
                    let direction = if kind == 'f' || kind == 't' {
                        Direction::Forward
                    } else {
                        Direction::Backward
                    };
                    let inclusive = kind == 'f' || kind == 'F';
                    let mut found_any = false;
                    {
                        let (view, doc) = current!(cx.editor);
                        let text = doc.text().slice(..);
                        let selection = doc.selection(view.id).clone().transform(|range| {
                            let head = range.cursor(text);
                            if let Some(dest) = find_char_on_line(
                                text,
                                head,
                                target,
                                direction,
                                inclusive,
                                effective_count,
                            ) {
                                found_any = true;
                                match direction {
                                    Direction::Forward => Range::new(head, dest),
                                    Direction::Backward => Range::new(dest, head),
                                }
                            } else {
                                range
                            }
                        });
                        if found_any {
                            doc.set_selection(view.id, selection);
                        }
                    }
                    if found_any {
                        apply_operator(cx, vim_op, Some(saved_selection));
                    }
                }
                VimEditTarget::GotoStart => {
                    let (view, doc) = current!(cx.editor);
                    let text = doc.text().slice(..);
                    let total_lines = text.len_lines().max(1);
                    let selection = doc.selection(view.id).clone().transform(|range| {
                        let cur_line = range.cursor_line(text);
                        let end = if cur_line + 1 < total_lines {
                            text.line_to_char(cur_line + 1)
                        } else {
                            text.len_chars()
                        };
                        Range::new(0, end)
                    });
                    doc.set_selection(view.id, selection);
                    apply_operator(cx, vim_op, Some(saved_selection));
                }
                VimEditTarget::Motion(ch) => {
                    handle_operator_key(
                        cx,
                        vim_op,
                        Some(effective_count),
                        None,
                        KeyEvent {
                            code: KeyCode::Char(ch),
                            modifiers: KeyModifiers::NONE,
                        },
                    );
                }
            }
            op == VimEditOp::Change && cx.editor.mode == Mode::Insert
        }
        LastVimEdit::DeleteChar { count } => {
            cx.count = std::num::NonZeroUsize::new(override_count.unwrap_or(count));
            vim_delete_char(cx);
            false
        }
        LastVimEdit::DeleteCharBefore { count } => {
            cx.count = std::num::NonZeroUsize::new(override_count.unwrap_or(count));
            vim_delete_char_before(cx);
            false
        }
        LastVimEdit::ReplaceChar { ch, count } => {
            apply_replace_char(cx, ch, override_count.unwrap_or(count));
            false
        }
        LastVimEdit::SwitchCase { count } => {
            cx.count = std::num::NonZeroUsize::new(override_count.unwrap_or(count));
            vim_switch_case(cx);
            false
        }
        LastVimEdit::JoinLines { count } => {
            cx.count = std::num::NonZeroUsize::new(override_count.unwrap_or(count));
            vim_join_lines(cx);
            false
        }
        LastVimEdit::Paste {
            before,
            register,
            count,
        } => {
            vim_paste_impl(cx, before, register, override_count.unwrap_or(count));
            false
        }
    }
}

pub fn vim_substitute_char(cx: &mut Context) {
    collapse_to_cursor(cx.editor);
    change_selection(cx);
}

pub fn vim_change_line(cx: &mut Context) {
    let count = cx.count();
    select_lines_inner(cx.editor, count);
    change_selection(cx);
}

pub fn vim_delete_to_line_end(cx: &mut Context) {
    let saved = {
        let (view, doc) = current!(cx.editor);
        doc.selection(view.id).clone()
    };
    handle_operator_key(cx, VimOperator::Delete, cx.count.map(|c| c.get()), None, KeyEvent {
        code: KeyCode::Char('$'),
        modifiers: helix_view::keyboard::KeyModifiers::NONE,
    });
    let _ = saved;
}

pub fn vim_change_to_line_end(cx: &mut Context) {
    handle_operator_key(cx, VimOperator::Change, cx.count.map(|c| c.get()), None, KeyEvent {
        code: KeyCode::Char('$'),
        modifiers: helix_view::keyboard::KeyModifiers::NONE,
    });
}

pub fn vim_yank_to_line_end(cx: &mut Context) {
    handle_operator_key(cx, VimOperator::Yank, cx.count.map(|c| c.get()), None, KeyEvent {
        code: KeyCode::Char('$'),
        modifiers: helix_view::keyboard::KeyModifiers::NONE,
    });
}

// --- Visual mode helpers (Char / Line / Block) ---

fn line_len_without_newline(line: helix_core::RopeSlice) -> usize {
    let len = line.len_chars();
    if len > 0 && line.char(len - 1) == '\n' {
        if len > 1 && line.char(len - 2) == '\r' {
            len - 2
        } else {
            len - 1
        }
    } else {
        len
    }
}

fn max_content_line_index(text: helix_core::RopeSlice) -> usize {
    let total = text.len_lines();
    if total > 1 && text.line(total - 1).len_chars() == 0 {
        total - 2
    } else {
        total.saturating_sub(1)
    }
}

fn grapheme_col_on_line(text: helix_core::RopeSlice, char_pos: usize) -> (usize, usize) {
    let row = text.char_to_line(char_pos.min(text.len_chars()));
    let line_start = text.line_to_char(row);
    let line_end = line_start + line_len_without_newline(text.line(row));
    let target = char_pos.clamp(line_start, line_end);
    let mut pos = line_start;
    let mut col = 0;
    while pos < target {
        pos = next_grapheme_boundary(text, pos);
        col += 1;
    }
    (row, col)
}

fn char_at_grapheme_col(
    text: helix_core::RopeSlice,
    row: usize,
    target_col: usize,
) -> (usize, usize) {
    let line_start = text.line_to_char(row);
    let line_no_nl = line_len_without_newline(text.line(row));
    let line_end = line_start + line_no_nl;
    let mut pos = line_start;
    let mut col = 0;
    while pos < line_end && col < target_col {
        pos = next_grapheme_boundary(text, pos);
        col += 1;
    }
    // Count total graphemes on line to know if line reaches `target_col`
    let mut total_cols = col;
    let mut scan = pos;
    while scan < line_end {
        scan = next_grapheme_boundary(text, scan);
        total_cols += 1;
    }
    (pos, total_cols)
}

pub fn apply_visual_block_selection(
    editor: &mut Editor,
    anchor_row: usize,
    anchor_col: usize,
    head_row: usize,
    head_col: usize,
) {
    let (view, doc) = current!(editor);
    let text = doc.text().slice(..);
    let max_line = max_content_line_index(text);
    let anchor_row = anchor_row.min(max_line);
    let head_row = head_row.min(max_line);
    let start_row = anchor_row.min(head_row);
    let end_row = anchor_row.max(head_row);
    let left_col = anchor_col.min(head_col);
    let right_col = anchor_col.max(head_col);

    let mut ranges = SmallVec::new();
    let mut primary_idx = 0usize;

    for row in start_row..=end_row {
        let (start_pos, total_cols) = char_at_grapheme_col(text, row, left_col);
        if left_col < total_cols {
            let (end_excl, _) = char_at_grapheme_col(text, row, right_col + 1);
            let end_pos = end_excl.max(next_grapheme_boundary(text, start_pos));
            let range = if head_col >= anchor_col {
                Range::new(start_pos, end_pos)
            } else {
                Range::new(end_pos, start_pos)
            };
            if row == head_row {
                primary_idx = ranges.len();
            }
            ranges.push(range);
        } else if row == head_row {
            // Keep a point cursor on head_row if it's shorter than left_col so cursor remains visible
            let line_start = text.line_to_char(row);
            let line_end = line_start + line_len_without_newline(text.line(row));
            primary_idx = ranges.len();
            ranges.push(Range::point(line_end));
        }
    }

    if ranges.is_empty() {
        let line_start = text.line_to_char(head_row);
        ranges.push(Range::point(line_start));
        primary_idx = 0;
    }

    let sel = Selection::new(ranges, primary_idx.min(doc.text().len_chars()));
    doc.set_selection(view.id, sel);
}

pub fn sync_visual_selection(editor: &mut Editor) {
    if editor.mode != Mode::Select {
        editor.visual_kind = VisualKind::None;
        return;
    }

    match editor.visual_kind {
        VisualKind::None => {
            editor.visual_kind = VisualKind::Char;
        }
        VisualKind::Char => {}
        VisualKind::Line { anchor_line } => {
            let (view, doc) = current!(editor);
            let text = doc.text().slice(..);
            let max_line = max_content_line_index(text);
            let anchor_line = anchor_line.min(max_line);
            let primary = doc.selection(view.id).primary();
            let cur_line = primary.cursor_line(text).min(max_line);

            let start_line = anchor_line.min(cur_line);
            let end_line = anchor_line.max(cur_line);
            let start = text.line_to_char(start_line);
            let end = text.line_to_char((end_line + 1).min(text.len_lines()));

            let range = if cur_line >= anchor_line {
                Range::new(start, end)
            } else {
                Range::new(end, start)
            };
            doc.set_selection(view.id, Selection::single(range.anchor, range.head));
        }
        VisualKind::Block {
            anchor_row,
            anchor_col,
            ..
        } => {
            let (new_row, new_col) = {
                let (view, doc) = current_ref!(editor);
                let text = doc.text().slice(..);
                let cursor = doc.selection(view.id).primary().cursor(text);
                grapheme_col_on_line(text, cursor)
            };
            editor.visual_kind = VisualKind::Block {
                anchor_row,
                anchor_col,
                head_row: new_row,
                head_col: new_col,
            };
            apply_visual_block_selection(editor, anchor_row, anchor_col, new_row, new_col);
        }
    }
}

/// Directly handle directional movements in Visual-Block mode so virtual column is preserved
/// across empty or shorter intermediate lines.
pub fn handle_visual_block_key(cx: &mut Context, event: KeyEvent) -> bool {
    let VisualKind::Block {
        anchor_row,
        anchor_col,
        mut head_row,
        mut head_col,
    } = cx.editor.visual_kind
    else {
        return false;
    };

    if event.modifiers.contains(KeyModifiers::CONTROL)
        || event.modifiers.contains(KeyModifiers::ALT)
    {
        return false;
    }

    let count = cx.editor.count.map_or(1, |c| c.get());
    let (max_line, cur_line_cols, first_non_ws_col, max_block_col) = {
        let (_, doc) = current_ref!(cx.editor);
        let text = doc.text().slice(..);
        let max_l = max_content_line_index(text);
        let row = head_row.min(max_l);
        let (_, total_cols) = char_at_grapheme_col(text, row, usize::MAX);
        let first_non_ws = text
            .line(row)
            .chars()
            .take_while(|c| *c == ' ' || *c == '\t')
            .count();
        let mut max_c = total_cols.saturating_sub(1);
        for r in anchor_row.min(row)..=anchor_row.max(row) {
            let (_, cols) = char_at_grapheme_col(text, r, usize::MAX);
            max_c = max_c.max(cols.saturating_sub(1));
        }
        (max_l, total_cols, first_non_ws, max_c)
    };

    match event.code {
        KeyCode::Char('h') | KeyCode::Left => {
            head_col = head_col.saturating_sub(count);
        }
        KeyCode::Char('l') | KeyCode::Right => {
            let limit = cur_line_cols.saturating_sub(1).max(head_col);
            head_col = (head_col + count).min(limit.max(max_block_col));
        }
        KeyCode::Char('j') | KeyCode::Down => {
            head_row = (head_row + count).min(max_line);
        }
        KeyCode::Char('k') | KeyCode::Up => {
            head_row = head_row.saturating_sub(count);
        }
        KeyCode::Char('0') | KeyCode::Home => {
            head_col = 0;
        }
        KeyCode::Char('^') => {
            head_col = first_non_ws_col;
        }
        KeyCode::Char('$') | KeyCode::End => {
            head_col = max_block_col;
        }
        KeyCode::Char('G') => {
            head_row = cx
                .editor
                .count
                .map_or(max_line, |c| c.get().saturating_sub(1).min(max_line));
        }
        _ => return false,
    }

    cx.editor.visual_kind = VisualKind::Block {
        anchor_row,
        anchor_col,
        head_row,
        head_col,
    };
    apply_visual_block_selection(cx.editor, anchor_row, anchor_col, head_row, head_col);
    true
}

pub fn vim_visual_char_mode(cx: &mut Context) {
    if cx.editor.mode == Mode::Select && matches!(cx.editor.visual_kind, VisualKind::Char) {
        vim_exit_visual_mode(cx);
        return;
    }
    collapse_to_cursor(cx.editor);
    select_mode(cx);
    cx.editor.visual_kind = VisualKind::Char;
}

pub fn vim_visual_line_mode(cx: &mut Context) {
    if cx.editor.mode == Mode::Select && matches!(cx.editor.visual_kind, VisualKind::Line { .. }) {
        vim_exit_visual_mode(cx);
        return;
    }
    let cur_line = {
        let (view, doc) = current_ref!(cx.editor);
        let text = doc.text().slice(..);
        doc.selection(view.id)
            .primary()
            .cursor_line(text)
            .min(max_content_line_index(text))
    };
    select_mode(cx);
    cx.editor.visual_kind = VisualKind::Line {
        anchor_line: cur_line,
    };
    sync_visual_selection(cx.editor);
}

pub fn vim_visual_block_mode(cx: &mut Context) {
    if cx.editor.mode == Mode::Select && matches!(cx.editor.visual_kind, VisualKind::Block { .. }) {
        vim_exit_visual_mode(cx);
        return;
    }
    let (row, col) = {
        let (view, doc) = current_ref!(cx.editor);
        let text = doc.text().slice(..);
        let cursor = doc.selection(view.id).primary().cursor(text);
        grapheme_col_on_line(text, cursor)
    };
    select_mode(cx);
    cx.editor.visual_kind = VisualKind::Block {
        anchor_row: row,
        anchor_col: col,
        head_row: row,
        head_col: col,
    };
    apply_visual_block_selection(cx.editor, row, col, row, col);
}

pub fn vim_exit_visual_mode(cx: &mut Context) {
    let primary_cursor = {
        let (view, doc) = current_ref!(cx.editor);
        let text = doc.text().slice(..);
        doc.selection(view.id).primary().cursor(text)
    };
    exit_select_mode(cx);
    cx.editor.visual_kind = VisualKind::None;
    {
        let (view, doc) = current!(cx.editor);
        let text = doc.text().slice(..);
        let pos = primary_cursor.min(text.len_chars());
        let next = next_grapheme_boundary(text, pos);
        let range = if next > pos {
            Range::new(pos, next)
        } else {
            Range::point(pos)
        };
        doc.set_selection(view.id, Selection::single(range.anchor, range.head));
    }
}

pub fn vim_visual_insert(cx: &mut Context) {
    if let VisualKind::Block {
        anchor_row,
        anchor_col,
        head_row,
        head_col,
    } = cx.editor.visual_kind
    {
        let start_row = anchor_row.min(head_row);
        let end_row = anchor_row.max(head_row);
        let left_col = anchor_col.min(head_col);
        {
            let (view, doc) = current!(cx.editor);
            let text = doc.text().slice(..);
            let max_line = max_content_line_index(text);
            let mut ranges = SmallVec::new();
            for row in start_row.min(max_line)..=end_row.min(max_line) {
                let (pos, total_cols) = char_at_grapheme_col(text, row, left_col);
                if left_col <= total_cols {
                    ranges.push(Range::point(pos));
                }
            }
            if !ranges.is_empty() {
                doc.set_selection(view.id, Selection::new(ranges, 0));
            }
        }
        cx.editor.visual_kind = VisualKind::None;
        enter_insert_mode(cx);
    } else {
        cx.editor.visual_kind = VisualKind::None;
        insert_at_line_start(cx);
    }
}

pub fn vim_visual_append(cx: &mut Context) {
    if let VisualKind::Block {
        anchor_row,
        anchor_col,
        head_row,
        head_col,
    } = cx.editor.visual_kind
    {
        let start_row = anchor_row.min(head_row);
        let end_row = anchor_row.max(head_row);
        let right_col = anchor_col.max(head_col);
        {
            let (view, doc) = current!(cx.editor);
            let text = doc.text().slice(..);
            let max_line = max_content_line_index(text);
            let mut ranges = SmallVec::new();
            for row in start_row.min(max_line)..=end_row.min(max_line) {
                let (pos, _) = char_at_grapheme_col(text, row, right_col + 1);
                ranges.push(Range::point(pos));
            }
            if !ranges.is_empty() {
                doc.set_selection(view.id, Selection::new(ranges, 0));
            }
        }
        cx.editor.visual_kind = VisualKind::None;
        enter_insert_mode(cx);
    } else {
        cx.editor.visual_kind = VisualKind::None;
        insert_at_line_end(cx);
    }
}

pub fn vim_visual_change(cx: &mut Context) {
    let was_block = matches!(cx.editor.visual_kind, VisualKind::Block { .. });
    cx.editor.visual_kind = VisualKind::None;
    change_selection_noyank(cx);
    if was_block {
        // Ensure every cursor is a clean point cursor at the deleted column start
        let (view, doc) = current!(cx.editor);
        let sel = doc
            .selection(view.id)
            .clone()
            .transform(|r| Range::point(r.from()));
        doc.set_selection(view.id, sel);
    }
}

pub fn vim_visual_delete(cx: &mut Context) {
    let was_block = matches!(cx.editor.visual_kind, VisualKind::Block { .. });
    cx.editor.visual_kind = VisualKind::None;
    delete_selection_noyank(cx);
    exit_select_mode(cx);
    if was_block {
        let (view, doc) = current!(cx.editor);
        let first = doc.selection(view.id).primary();
        doc.set_selection(view.id, Selection::single(first.anchor, first.head));
    }
    collapse_to_cursor(cx.editor);
}

pub fn vim_visual_yank(cx: &mut Context) {
    let was_block = matches!(cx.editor.visual_kind, VisualKind::Block { .. });
    cx.editor.visual_kind = VisualKind::None;
    yank(cx);
    exit_select_mode(cx);
    if was_block {
        let (view, doc) = current!(cx.editor);
        let first = doc.selection(view.id).primary();
        doc.set_selection(view.id, Selection::single(first.anchor, first.head));
    }
    collapse_to_cursor(cx.editor);
}

pub fn vim_visual_indent(cx: &mut Context) {
    cx.editor.visual_kind = VisualKind::None;
    indent(cx);
    exit_select_mode(cx);
    collapse_to_cursor(cx.editor);
}

pub fn vim_visual_unindent(cx: &mut Context) {
    cx.editor.visual_kind = VisualKind::None;
    unindent(cx);
    exit_select_mode(cx);
    collapse_to_cursor(cx.editor);
}

pub fn vim_visual_comment(cx: &mut Context) {
    cx.editor.visual_kind = VisualKind::None;
    toggle_comments(cx);
    exit_select_mode(cx);
    collapse_to_cursor(cx.editor);
}

pub fn vim_exit_insert_mode(cx: &mut Context) {
    doc_mut!(cx.editor).restore_cursor = false;
    normal_mode(cx);
    let (view, doc) = current!(cx.editor);
    let text = doc.text().slice(..);
    let selection = doc.selection(view.id).clone().transform(|range| {
        let head = range.cursor(text);
        let line_start = text.line_to_char(text.char_to_line(head));
        let pos = if head > line_start {
            prev_grapheme_boundary(text, head)
        } else {
            head
        };
        let pos = clamp_cursor_to_line(text, pos);
        let next = next_grapheme_boundary(text, pos);
        if next > pos {
            Range::new(pos, next)
        } else {
            Range::point(pos)
        }
    });
    doc.set_selection(view.id, selection);
}

// --- LazyVim convenience actions ---

pub fn vim_save_file(cx: &mut Context) {
    if cx.editor.mode() == Mode::Insert {
        normal_mode(cx);
    }
    cx.callback.push(Box::new(|_compositor, ctx| {
        if let Err(err) = typed::write_current_doc(ctx) {
            ctx.editor.set_error(format!("{err}"));
        }
    }));
}

pub fn vim_format_doc(cx: &mut Context) {
    cx.callback.push(Box::new(|_compositor, ctx| {
        if let Err(err) = typed::format_current_doc(ctx) {
            ctx.editor.set_error(format!("{err}"));
        }
    }));
}

pub fn toggle_inlay_hints(cx: &mut Context) {
    let mut new_config = (*cx.editor.config()).clone();
    new_config.lsp.display_inlay_hints = !new_config.lsp.display_inlay_hints;
    let enabled = new_config.lsp.display_inlay_hints;
    if !enabled {
        for doc in cx.editor.documents_mut() {
            doc.reset_all_inlay_hints();
        }
    } else {
        for doc in cx.editor.documents_mut() {
            doc.inlay_hints_oudated = true;
        }
    }
    let _ = cx
        .editor
        .config_events
        .0
        .send(helix_view::editor::ConfigEvent::Update(Box::new(
            new_config,
        )));
    cx.editor.set_status(if enabled {
        "Inlay hints: enabled"
    } else {
        "Inlay hints: disabled"
    });
}

struct LineDiagnosticsBox {
    text: tui::text::Text<'static>,
}

impl crate::compositor::Component for LineDiagnosticsBox {
    fn render(
        &mut self,
        area: helix_view::graphics::Rect,
        surface: &mut tui::buffer::Buffer,
        cx: &mut crate::compositor::Context,
    ) {
        use tui::widgets::{Paragraph, Widget, Wrap};
        let para = Paragraph::new(&self.text)
            .wrap(Wrap { trim: false })
            .scroll((cx.scroll.unwrap_or_default() as u16, 0));
        para.render(area, surface);
    }

    fn required_size(&mut self, viewport: (u16, u16)) -> Option<(u16, u16)> {
        let max_w = viewport.0.clamp(16, 96);
        let (w, h) = crate::ui::text::required_size(&self.text, max_w);
        Some((w.max(20).min(viewport.0), h.max(1).min(viewport.1)))
    }
}

pub fn vim_show_line_diagnostics(cx: &mut Context) {
    use helix_core::diagnostic::{NumberOrString, Severity};
    use helix_view::graphics::Modifier;

    let (lines, count) = {
        let (view, doc) = current_ref!(cx.editor);
        let text = doc.text().slice(..);
        let total_chars = text.len_chars();
        let cur_line = doc.selection(view.id).primary().cursor_line(text);

        let matching: Vec<_> = doc
            .diagnostics()
            .iter()
            .filter(|d| {
                if d.line == cur_line {
                    return true;
                }
                let s_line = text.char_to_line(d.range.start.min(total_chars));
                let e_line = text.char_to_line(d.range.end.saturating_sub(1).min(total_chars));
                s_line <= cur_line && cur_line <= e_line
            })
            .collect();

        if matching.is_empty() {
            (Vec::new(), 0)
        } else {
            let theme = &cx.editor.theme;
            let err_style = theme.get("error").add_modifier(Modifier::BOLD);
            let warn_style = theme.get("warning").add_modifier(Modifier::BOLD);
            let info_style = theme.get("info").add_modifier(Modifier::BOLD);
            let hint_style = theme.get("hint").add_modifier(Modifier::BOLD);
            let meta_style = theme.get("ui.text.inactive");
            let msg_style = theme.get("ui.text");

            let mut out_lines: Vec<Spans<'static>> = Vec::new();
            for (idx, diag) in matching.iter().enumerate() {
                if idx > 0 {
                    out_lines.push(Spans::from(Span::styled(
                        "────────────────────────────────",
                        meta_style,
                    )));
                }
                let (sev_label, sev_style) = match diag.severity {
                    Some(Severity::Error) => ("ERROR", err_style),
                    Some(Severity::Warning) | None => ("WARN", warn_style),
                    Some(Severity::Info) => ("INFO", info_style),
                    Some(Severity::Hint) => ("HINT", hint_style),
                };
                let source_name = diag
                    .source
                    .clone()
                    .or_else(|| {
                        diag.provider
                            .language_server_id()
                            .and_then(|id| cx.editor.language_servers.get_by_id(id))
                            .map(|ls| ls.name().to_string())
                    })
                    .unwrap_or_else(|| "lsp".to_string());
                let code_str = match &diag.code {
                    Some(NumberOrString::Number(n)) => format!(" [{n}]"),
                    Some(NumberOrString::String(s)) => format!(" [{s}]"),
                    None => String::new(),
                };
                out_lines.push(Spans::from(vec![
                    Span::styled(format!("■ {sev_label} "), sev_style),
                    Span::styled(format!("({source_name}{code_str})"), meta_style),
                ]));

                for msg_line in diag.message.lines() {
                    out_lines.push(Spans::from(Span::styled(
                        format!("  {msg_line}"),
                        msg_style,
                    )));
                }
            }
            (out_lines, matching.len())
        }
    };

    if count == 0 {
        cx.editor.set_status("No diagnostics on current line");
        return;
    }

    let box_comp = LineDiagnosticsBox {
        text: tui::text::Text::from(lines),
    };
    let popup = ui::Popup::new("line-diagnostics", box_comp).auto_close(true);
    cx.callback.push(Box::new(move |compositor, _ctx| {
        compositor.replace_or_push("line-diagnostics", popup);
    }));
}

#[cfg(test)]
mod vim_cursor_tests {
    use super::*;
    use helix_core::{doc_formatter::TextFormat, text_annotations::TextAnnotations, Rope};

    #[test]
    fn clamp_empty_file_does_not_panic() {
        let rope = Rope::from("");
        let slice = rope.slice(..);
        assert_eq!(clamp_cursor_to_line(slice, 0), 0);
        let r = vim_move_horizontally_in_line(
            slice,
            Range::point(0),
            Direction::Forward,
            5,
            Movement::Move,
        );
        assert_eq!(r.cursor(slice), 0);
        let r = vim_move_horizontally_in_line(
            slice,
            Range::point(0),
            Direction::Backward,
            5,
            Movement::Move,
        );
        assert_eq!(r.cursor(slice), 0);
    }

    #[test]
    fn horizontal_movement_never_crosses_lines_or_lands_on_newline() {
        let rope = Rope::from("abc\n\r\nx\n你好🙂\nend");
        let slice = rope.slice(..);

        // Line 0: "abc\n" (indices 0,1,2; newline at 3)
        let r = vim_move_horizontally_in_line(
            slice,
            Range::point(0),
            Direction::Forward,
            10,
            Movement::Move,
        );
        assert_eq!(r.cursor(slice), 2);
        let r = vim_move_horizontally_in_line(
            slice,
            Range::point(2),
            Direction::Forward,
            1,
            Movement::Move,
        );
        assert_eq!(r.cursor(slice), 2);
        let r = vim_move_horizontally_in_line(
            slice,
            Range::point(1),
            Direction::Backward,
            10,
            Movement::Move,
        );
        assert_eq!(r.cursor(slice), 0);

        // Line 1: "\r\n" (empty line at index 4)
        let line1 = slice.line_to_char(1);
        assert_eq!(clamp_cursor_to_line(slice, line1), line1);
        let r = vim_move_horizontally_in_line(
            slice,
            Range::point(line1),
            Direction::Forward,
            3,
            Movement::Move,
        );
        assert_eq!(r.cursor(slice), line1);
        let r = vim_move_horizontally_in_line(
            slice,
            Range::point(line1),
            Direction::Backward,
            3,
            Movement::Move,
        );
        assert_eq!(r.cursor(slice), line1);

        // Line 2: "x\n" (single-char line)
        let line2 = slice.line_to_char(2);
        let r = vim_move_horizontally_in_line(
            slice,
            Range::point(line2),
            Direction::Forward,
            1,
            Movement::Move,
        );
        assert_eq!(r.cursor(slice), line2);

        // Line 3: "你好🙂\n" (multibyte UTF-8 & emoji)
        let line3 = slice.line_to_char(3);
        let r = vim_move_horizontally_in_line(
            slice,
            Range::point(line3),
            Direction::Forward,
            10,
            Movement::Move,
        );
        assert_eq!(slice.char(r.cursor(slice)), '🙂');

        // Line 4: "end" (last line without trailing newline)
        let line4 = slice.line_to_char(4);
        let r = vim_move_horizontally_in_line(
            slice,
            Range::point(line4),
            Direction::Forward,
            10,
            Movement::Move,
        );
        assert_eq!(slice.char(r.cursor(slice)), 'd');
    }

    #[test]
    fn vertical_movement_clamps_to_last_char_and_preserves_old_visual_position() {
        let rope = Rope::from("abcdefgh\nab\n\nabcdefgh\n");
        let slice = rope.slice(..);
        let text_fmt = TextFormat::default();
        let mut annotations = TextAnnotations::default();

        // Start on line 0 at col 6 ('g')
        let start = Range::point(6);
        // Move down to short line 1 ("ab\n"): should clamp to 'b' (index 10) while keeping col 6
        let moved1 = move_vertically_visual(
            slice,
            start,
            Direction::Forward,
            1,
            Movement::Move,
            &text_fmt,
            &mut annotations,
        );
        let clamped1 = vim_clamp_vertical_range(slice, moved1, Movement::Move);
        assert_eq!(slice.char(clamped1.cursor(slice)), 'b');
        assert_eq!(clamped1.old_visual_position, Some((0, 6)));

        // Move down to empty line 2 ("\n"): should clamp to line_start (12) while keeping col 6
        let moved2 = move_vertically_visual(
            slice,
            clamped1,
            Direction::Forward,
            1,
            Movement::Move,
            &text_fmt,
            &mut annotations,
        );
        let clamped2 = vim_clamp_vertical_range(slice, moved2, Movement::Move);
        assert_eq!(clamped2.cursor(slice), slice.line_to_char(2));
        assert_eq!(clamped2.old_visual_position, Some((0, 6)));

        // Move down to long line 3 ("abcdefgh\n"): should restore col 6 ('g')
        let moved3 = move_vertically_visual(
            slice,
            clamped2,
            Direction::Forward,
            1,
            Movement::Move,
            &text_fmt,
            &mut annotations,
        );
        let clamped3 = vim_clamp_vertical_range(slice, moved3, Movement::Move);
        assert_eq!(slice.char(clamped3.cursor(slice)), 'g');
    }

    #[test]
    fn visual_extend_horizontal_does_not_cross_line() {
        let rope = Rope::from("ab\ncd\n");
        let slice = rope.slice(..);

        // Start Visual selection on 'a' (Range 0..1), extend right by 5 -> stops on 'b' (Range 0..2)
        let r = vim_move_horizontally_in_line(
            slice,
            Range::new(0, 1),
            Direction::Forward,
            5,
            Movement::Extend,
        );
        assert_eq!(r.cursor(slice), 1);
        assert_eq!(r.from(), 0);
        assert_eq!(r.to(), 2);

        // Start on line 1 'c' (Range 3..4), extend left by 5 -> stays on 'c'
        let r = vim_move_horizontally_in_line(
            slice,
            Range::new(3, 4),
            Direction::Backward,
            5,
            Movement::Extend,
        );
        assert_eq!(r.cursor(slice), 3);
    }
}
