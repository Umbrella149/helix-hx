use super::*;
use helix_core::{
    graphemes::{next_grapheme_boundary, prev_grapheme_boundary},
    movement::{self, Direction},
    textobject, Range, Selection,
};
use helix_view::{document::Mode, input::KeyEvent, keyboard::KeyCode, Editor};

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
        apply_operator(cx, op, Some(saved_selection));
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
        apply_operator(cx, op, Some(saved_selection));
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
                apply_operator(cx, op, Some(saved_selection));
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
                apply_operator(cx, op, Some(saved_selection));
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
        apply_operator(cx, op, Some(saved_selection));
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

pub fn vim_move_next_word_start(cx: &mut Context) {
    move_next_word_start(cx);
    collapse_to_cursor(cx.editor);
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
    collapse_to_cursor(cx.editor);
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
    delete_selection(cx);
    collapse_to_cursor(cx.editor);
}

pub fn vim_delete_char_before(cx: &mut Context) {
    let count = cx.count();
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
        delete_selection(cx);
        collapse_to_cursor(cx.editor);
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

// --- Visual mode helpers ---

pub fn vim_visual_line_mode(cx: &mut Context) {
    select_mode(cx);
    select_full_lines(cx.editor, 1, Direction::Forward);
}

pub fn vim_exit_visual_mode(cx: &mut Context) {
    exit_select_mode(cx);
    collapse_to_cursor(cx.editor);
}

pub fn vim_visual_delete(cx: &mut Context) {
    delete_selection(cx);
    exit_select_mode(cx);
    collapse_to_cursor(cx.editor);
}

pub fn vim_visual_yank(cx: &mut Context) {
    yank(cx);
    exit_select_mode(cx);
    collapse_to_cursor(cx.editor);
}

pub fn vim_visual_indent(cx: &mut Context) {
    indent(cx);
    exit_select_mode(cx);
    collapse_to_cursor(cx.editor);
}

pub fn vim_visual_unindent(cx: &mut Context) {
    unindent(cx);
    exit_select_mode(cx);
    collapse_to_cursor(cx.editor);
}

pub fn vim_visual_comment(cx: &mut Context) {
    toggle_comments(cx);
    exit_select_mode(cx);
    collapse_to_cursor(cx.editor);
}

pub fn vim_exit_insert_mode(cx: &mut Context) {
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
