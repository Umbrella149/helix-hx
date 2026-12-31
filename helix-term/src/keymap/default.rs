use std::collections::HashMap;

use super::macros::keymap;
use super::{KeyTrie, Mode};
use helix_core::hashmap;

pub fn default() -> HashMap<Mode, KeyTrie> {
    let normal = keymap!({ "Normal mode (Vim)"
        "h" | "left" => vim_move_char_left,
        "j" | "down" => vim_move_visual_line_down,
        "k" | "up" => vim_move_visual_line_up,
        "l" | "right" => vim_move_char_right,

        "w" => vim_move_next_word_start,
        "b" => vim_move_prev_word_start,
        "e" => vim_move_next_word_end,
        "W" => vim_move_next_long_word_start,
        "B" => vim_move_prev_long_word_start,
        "E" => vim_move_next_long_word_end,

        "0" | "home" => goto_line_start,
        "^" => goto_first_nonwhitespace,
        "$" | "end" => goto_line_end,
        "%" => match_brackets,
        "G" => vim_goto_line_or_eof,

        "r" => vim_replace_char,
        "~" => vim_switch_case,

        "v" => vim_visual_char_mode,
        "V" => vim_visual_line_mode,
        "C-v" => vim_visual_block_mode,

        "d" => vim_operator_delete,
        "c" => vim_operator_change,
        "y" => vim_operator_yank,
        ">" => vim_operator_indent,
        "<" => vim_operator_unindent,
        "=" => vim_operator_format,

        "x" => vim_delete_char,
        "X" => vim_delete_char_before,
        "D" => vim_show_line_diagnostics,
        "C" => vim_change_to_line_end,
        "Y" => vim_yank_to_line_end,
        "s" => vim_substitute_char,
        "S" => vim_change_line,

        "i" => insert_mode,
        "I" => insert_at_line_start,
        "a" => append_mode,
        "A" => insert_at_line_end,
        "o" => open_below,
        "O" => open_above,

        "u" => undo,
        "C-r" | "U" => redo,
        "p" => vim_paste_after,
        "P" => vim_paste_before,
        "J" => vim_join_lines,
        "K" => hover,

        "H" => goto_previous_buffer,
        "L" => goto_next_buffer,

        "/" => search,
        "?" => rsearch,
        "n" => search_next,
        "N" => search_prev,
        "*" => search_selection_detect_word_boundaries,

        ":" => command_mode,
        "esc" => collapse_selection,

        // Multi-cursor power (preserved on Alt keys)
        "A-c" => copy_selection_on_next_line,
        "A-C" => copy_selection_on_prev_line,
        "A-s" => split_selection_on_newline,
        "A-," => keep_primary_selection,
        "A-o" | "A-up" => expand_selection,
        "A-i" | "A-down" => shrink_selection,

        "g" => { "Goto / Vim g"
            "g" => vim_goto_line_or_sof,
            "c" => vim_operator_comment,
            "|" => goto_column,
            "e" => goto_last_line,
            "f" => goto_file,
            "h" => goto_line_start,
            "l" => goto_line_end,
            "s" => goto_first_nonwhitespace,
            "d" => goto_definition,
            "D" => goto_declaration,
            "y" => goto_type_definition,
            "r" => goto_reference,
            "i" => goto_implementation,
            "t" => goto_next_buffer,
            "T" => goto_previous_buffer,
            "a" => goto_last_accessed_file,
            "m" => goto_last_modified_file,
            "." => goto_last_modification,
            "w" => goto_word,
        },

        "[" => { "Prev"
            "b" => goto_previous_buffer,
            "d" => goto_prev_diag,
            "D" => goto_first_diag,
            "g" => goto_prev_change,
            "G" => goto_first_change,
            "f" => goto_prev_function,
            "t" => goto_prev_class,
            "a" => goto_prev_parameter,
            "c" => goto_prev_comment,
            "p" => goto_prev_paragraph,
            "space" => add_newline_above,
        },
        "]" => { "Next"
            "b" => goto_next_buffer,
            "d" => goto_next_diag,
            "D" => goto_last_diag,
            "g" => goto_next_change,
            "G" => goto_last_change,
            "f" => goto_next_function,
            "t" => goto_next_class,
            "a" => goto_next_parameter,
            "c" => goto_next_comment,
            "p" => goto_next_paragraph,
            "space" => add_newline_below,
        },

        "m" => { "Match / Surround"
            "m" => match_brackets,
            "s" => surround_add,
            "r" => surround_replace,
            "d" => surround_delete,
            "a" => select_textobject_around,
            "i" => select_textobject_inner,
        },

        "z" => { "View"
            "z" | "c" => align_view_center,
            "t" => align_view_top,
            "b" => align_view_bottom,
            "m" => align_view_middle,
            "k" | "up" => scroll_up,
            "j" | "down" => scroll_down,
        },

        // LazyVim window navigation & scrolling
        "C-h" => jump_view_left,
        "C-j" => jump_view_down,
        "C-k" => jump_view_up,
        "C-l" => jump_view_right,
        "C-s" => vim_save_file,
        "C-\\" => toggle_terminal_float,
        "C-b" | "pageup" => page_up,
        "C-f" | "pagedown" => page_down,
        "C-u" => page_cursor_half_up,
        "C-d" => page_cursor_half_down,
        "C-i" | "tab" => jump_forward,
        "C-o" => jump_backward,

        "C-w" => { "Window"
            "C-w" | "w" => rotate_view,
            "C-s" | "s" => hsplit,
            "C-v" | "v" => vsplit,
            "C-t" | "t" => transpose_view,
            "f" => goto_file_hsplit,
            "F" => goto_file_vsplit,
            "C-q" | "q" => wclose,
            "C-o" | "o" => wonly,
            "C-h" | "h" | "left" => jump_view_left,
            "C-j" | "j" | "down" => jump_view_down,
            "C-k" | "k" | "up" => jump_view_up,
            "C-l" | "l" | "right" => jump_view_right,
            "L" => swap_view_right,
            "K" => swap_view_up,
            "H" => swap_view_left,
            "J" => swap_view_down,
            "n" => { "New split scratch buffer"
                "C-s" | "s" => hsplit_new,
                "C-v" | "v" => vsplit_new,
            },
        },

        // LazyVim <Space> Leader
        "space" => { "Leader (LazyVim)"
            "space" => file_picker_in_current_directory,
            "/" => global_search,
            "e" => toggle_file_tree,
            "E" => focus_file_tree,
            "'" => last_picker,
            "?" => command_palette,
            "f" => { "Find"
                "f" => file_picker_in_current_directory,
                "F" => file_picker,
                "b" => buffer_picker,
                "r" => jumplist_picker,
                "e" => file_explorer_in_current_buffer_directory,
            },
            "s" => { "Search"
                "g" => global_search,
                "G" => global_search_in_workspace,
                "s" => lsp_or_syntax_symbol_picker,
                "S" => lsp_or_syntax_workspace_symbol_picker,
                "d" => diagnostics_picker,
                "D" => workspace_diagnostics_picker,
            },
            "b" => { "Buffer"
                "b" => buffer_picker,
                "d" => vim_buffer_close,
                "D" => vim_buffer_close_force,
                "o" => vim_buffer_close_others,
                "n" => goto_next_buffer,
                "p" => goto_previous_buffer,
            },
            "q" => { "Session"
                "s" => session_restore_cmd,
                "l" => session_restore_last_cmd,
                "w" => session_save_cmd,
            },
            "t" => { "Terminal"
                "t" => toggle_terminal_float,
                "h" => toggle_terminal_bottom,
            },
            "c" => { "Code / LSP"
                "a" => code_action,
                "r" => rename_symbol,
                "f" => vim_format_doc,
                "d" => diagnostics_picker,
                "D" => workspace_diagnostics_picker,
                "k" => hover,
                "h" => select_references_to_symbol_under_cursor,
            },
            "g" => { "Git"
                "g" => changed_file_picker,
            },
            "u" => { "UI / Toggles"
                "h" => toggle_inlay_hints,
            },
            "w" => { "Window"
                "C-w" | "w" => rotate_view,
                "C-s" | "s" => hsplit,
                "C-v" | "v" => vsplit,
                "C-t" | "t" => transpose_view,
                "f" => goto_file_hsplit,
                "F" => goto_file_vsplit,
                "C-q" | "q" => wclose,
                "C-o" | "o" => wonly,
                "C-h" | "h" | "left" => jump_view_left,
                "C-j" | "j" | "down" => jump_view_down,
                "C-k" | "k" | "up" => jump_view_up,
                "C-l" | "l" | "right" => jump_view_right,
                "L" => swap_view_right,
                "K" => swap_view_up,
                "H" => swap_view_left,
                "J" => swap_view_down,
                "n" => { "New split scratch buffer"
                    "C-s" | "s" => hsplit_new,
                    "C-v" | "v" => vsplit_new,
                },
            },
        },

        "\"" => select_register,
        "q" => record_macro,
        "@" => replay_macro,
        "|" => shell_pipe,
        "!" => shell_insert_output,
        "C-z" => suspend,
        "C-a" => increment,
        "C-x" => decrement,
    });

    let mut select = normal.clone();
    select.merge_nodes(keymap!({ "Visual mode (Vim)"
        "h" | "left" => vim_extend_char_left,
        "j" | "down" => vim_extend_visual_line_down,
        "k" | "up" => vim_extend_visual_line_up,
        "l" | "right" => vim_extend_char_right,

        "w" => extend_next_word_start,
        "b" => extend_prev_word_start,
        "e" => extend_next_word_end,
        "W" => extend_next_long_word_start,
        "B" => extend_prev_long_word_start,
        "E" => extend_next_long_word_end,

        "0" | "home" => extend_to_line_start,
        "^" => extend_to_first_nonwhitespace,
        "$" | "end" => extend_to_line_end,
        "G" => extend_to_last_line,

        "i" => select_textobject_inner,
        "a" => select_textobject_around,

        "d" | "x" => vim_visual_delete,
        "c" => vim_visual_change,
        "y" => vim_visual_yank,
        "p" => vim_paste_after,
        "P" => vim_paste_before,
        ">" => vim_visual_indent,
        "<" => vim_visual_unindent,
        "I" => vim_visual_insert,
        "A" => vim_visual_append,

        "esc" => vim_exit_visual_mode,
        "v" => vim_visual_char_mode,
        "V" => vim_visual_line_mode,
        "C-v" => vim_visual_block_mode,

        "g" => { "Visual g"
            "c" => vim_visual_comment,
            "g" => extend_to_file_start,
            "|" => extend_to_column,
            "e" => extend_to_last_line,
            "k" => extend_line_up,
            "j" => extend_line_down,
            "w" => extend_to_word,
        },
    }));

    let insert = keymap!({ "Insert mode"
        "esc" => vim_exit_insert_mode,
        "j" => { "Escape"
            "k" => vim_exit_insert_mode,
            "j" => vim_exit_insert_mode,
        },

        "C-s" => vim_save_file,
        "C-x" => completion,
        "C-r" => insert_register,

        "C-w" | "A-backspace" => delete_word_backward,
        "A-d" | "A-del" => delete_word_forward,
        "C-u" => kill_to_line_start,
        "C-k" => kill_to_line_end,
        "C-h" | "backspace" | "S-backspace" => delete_char_backward,
        "C-d" | "del" => delete_char_forward,
        "C-j" | "ret" => insert_newline,
        "tab" => smart_tab,
        "S-tab" => insert_tab,

        "up" => move_visual_line_up,
        "down" => move_visual_line_down,
        "left" => move_char_left,
        "right" => move_char_right,
        "pageup" => page_up,
        "pagedown" => page_down,
        "home" => goto_line_start,
        "end" => goto_line_end_newline,
    });

    hashmap!(
        Mode::Normal => normal,
        Mode::Select => select,
        Mode::Insert => insert,
    )
}
