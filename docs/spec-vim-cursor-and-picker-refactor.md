# Spec: Vim 行尾光标边界约束、`<Space>f`/`<Space>s` 键位重构与 Picker 根目录/热切换增强

> **状态**：已确认，待实施  
> **适用仓库**：`helix-hx`（请同时遵循根目录 [AGENTS.md](../AGENTS.md) 中的工程不变量与维护规范）

---

## 1. 背景与目标

本次迭代解决以下四项日常高频痛点，进一步对齐 Vim / Neovim（LazyVim）肌肉记忆并消除文件查找与全文搜索的黑盒感：

1. **行尾换行符与 `h`/`l` 跨行问题**：在 Normal 与 Visual 模式下，光标不应停留在行尾换行符 `\n` 上，且 `h`/`l` 不应跨行移动。
2. **快捷键语义重构**：将 `<Space>f`（Find：定位文件/Buffer/历史）与 `<Space>s`（Search：搜索文本/符号/诊断）清晰拆分，移除旧的 `<Space>fg`/`fs`/`fS`。
3. **根目录策略统一与可视化**：Find File 与 Grep 统一以 **CWD（启动 `hx` 时的工作目录）** 为默认根目录、**项目根（Workspace / Git Root）** 为大写变体根目录，并在 Picker 顶部边框直接显示当前搜索根路径。
4. **Picker 内过滤规则实时热切换**：在 File Picker 与 Global Search 内提供两个独立热切换开关（`Alt-h` 隐藏文件、`Alt-i` 忽略文件），保留输入词实时重扫，仅对当前 Picker 临时生效。

---

## 2. 需求一：Vim 风格行内光标边界约束

### 2.1 目标行为（对齐 Vim / Neovim 默认行为）

设某行行首字符索引为 `line_start`，行尾换行符起始索引为 `line_end = line_end_char_index(&text, line)`：
- **非空行**（`line_end > line_start`）：最后一个实体字符（grapheme）的起始位置为 `last_char = prev_grapheme_boundary(text, line_end)`。
- **空行**（`line_end == line_start`）：唯一合法位置为 `line_start`（第 0 列）。

| 模式 | 操作 | 期望行为 |
| :--- | :--- | :--- |
| **Normal** | `l` / `→`（含计数如 `5l`） | 在当前行内向右移动最多 `count` 个 grapheme，**钳制在 `last_char`**；空行保持在 `line_start`；**绝不落在 `\n` 上，绝不跨到下一行**。 |
| **Normal** | `h` / `←`（含计数如 `5h`） | 在当前行内向左移动最多 `count` 个 grapheme，**钳制在 `line_start`**；**绝不跨到上一行**。 |
| **Normal** | `j` / `k` / `↓` / `↑` | 上下移动时若目标列超过目标行 `last_char`，光标**钳制在目标行 `last_char`**（空行停在 `line_start`），**不落在 `\n` 上**；同时保留 `old_visual_position`（期望列），后续移回更长的行时恢复原列。 |
| **Normal** | `$` / `End` | 保持停在 `last_char`（空行停在 `line_start`）。 |
| **Visual (`v` / `Ctrl-v`)** | `l` / `→`、`h` / `←` | 与 Normal 一致：**不跨行**，右边界钳制在 `last_char`（空行停在 `line_start`），左边界钳制在 `line_start`。 |
| **Visual (`v` / `Ctrl-v`)** | `j` / `k` / `↓` / `↑` | 上下扩选到较短行时，光标同样不落在 `\n` 上（`Visual-Line` `V` 维持整行锁定逻辑不受影响）。 |
| **Insert** | 任意输入与方向键 | **不受此限制**，必须允许光标位于行尾实体字符之后（支持 `a`/`A` 及正常行尾追加）。通过 `Esc` / `jk` / `jj` 退回 Normal 时，由 `vim_exit_insert_mode` 左移并确保光标落在 `[line_start, last_char]` 内。 |

### 2.2 边界用例清单
- 空文件（0 字节）按 `h` / `l` / `j` / `k` 不 panic。
- 空行（仅 `\n` 或 `\r\n`）按 `h` / `l` 保持在列 0，不跨行。
- 仅含 1 个字符的行按 `h` / `l` 保持在该字符上，不移到 `\n`。
- 含多字节 UTF-8 字符（中文、Emoji、组合字符）的行，按 grapheme 边界精确停在最后一个完整字符上。
- 文件最后一行（无尾随 `\n`）按 `l` 停在最后一个字符上，不越界。
- `Ctrl-v` 列块模式在长短不一的多行上执行 `l`/`h`/`j`/`k`/`I`/`A`/`d`/`c`/`y` 保持正常。

### 2.3 推荐实现方案
遵循 `AGENTS.md` 低侵入原则，避免修改 Helix 上游 `helix-core::movement::move_horizontally` 影响内部依赖（如 Insert 模式方向键或命令内部调用）：
- 在 `helix-term/src/commands/vim.rs` 中新增 Vim 专用移动命令：
  - `vim_move_char_left` / `vim_move_char_right`
  - `vim_move_visual_line_up` / `vim_move_visual_line_down`（调用原有垂直移动后对非 Insert 模式结果执行行内 `last_char` 钳制，同时保留 `old_visual_position`）
  - `vim_extend_char_left` / `vim_extend_char_right`
  - `vim_extend_visual_line_up` / `vim_extend_visual_line_down`
- 在 `helix-term/src/keymap/default.rs` 中将 Normal 模式的 `h`/`l`/`j`/`k`/方向键、Visual（Select）模式的 `h`/`l`/`j`/`k`/方向键绑定至上述新命令；**Insert 模式的方向键保持原有 `move_char_left`/`move_char_right`/`move_visual_line_up`/`move_visual_line_down` 不变**。

---

## 3. 需求二：`<Space>f` 与 `<Space>s` 快捷键语义重构

### 3.1 键位变更总表

| 分类 | 新快捷键 | 绑定功能 | 变更说明 |
| :--- | :--- | :--- | :--- |
| **Find (`<Space>f`)** | `<Space><Space>` | Find Files（**CWD**） | 根目录改为 CWD |
| | `<Space>ff` | Find Files（**CWD**） | 根目录改为 CWD |
| | `<Space>fF` | Find Files（**项目根 / Workspace Root**） | 根目录改为 `find_workspace().0` |
| | `<Space>fb` | 搜索已打开的 Buffer（`buffer_picker`） | 保持不变 |
| | `<Space>fr` | 跳转历史列表（`jumplist_picker`） | 保持不变 |
| | `<Space>fe` | 当前 Buffer 目录文件浏览器 | 保持不变 |
| **Search (`<Space>s`)** | `<Space>/` | Global Grep（**CWD**） | 根目录为 CWD |
| | `<Space>sg` | Global Grep（**CWD**） | **新增**（替代原 `<Space>fg`） |
| | `<Space>sG` | Global Grep（**项目根 / Workspace Root**） | **新增**（与 `<Space>fF` 对称） |
| | `<Space>ss` | 搜索当前文档符号（`lsp_or_syntax_symbol_picker`） | **新增**（替代原 `<Space>fs`） |
| | `<Space>sS` | 搜索工作区符号（`lsp_or_syntax_workspace_symbol_picker`） | **新增**（替代原 `<Space>fS`） |
| | `<Space>sd` | 当前文档诊断列表（`diagnostics_picker`） | **新增**（`<Space>cd` 可保留） |
| | `<Space>sD` | 工作区诊断列表（`workspace_diagnostics_picker`） | **新增**（`<Space>cD` 可保留） |

### 3.2 移除的旧快捷键
从 `helix-term/src/keymap/default.rs` 的 `<Space>f` 子菜单中**直接移除**：
- `<Space>fg`
- `<Space>fs`
- `<Space>fS`

---

## 4. 需求三：File Picker 与 Global Search 根目录统一及标题显示

### 4.1 根目录解析规则
- **CWD（默认：`<Space>ff` / `<Space><Space>` / `<Space>sg` / `<Space>/`）**：
  - 使用 `helix_stdx::env::current_working_dir()`（即启动 `hx` 时的当前工作目录）。
- **项目根 / Root（大写变体：`<Space>fF` / `<Space>sG`）**：
  - 使用 `helix_loader::find_workspace().0`（从 CWD 向上查找首个含 `.git` / `.svn` / `.jj` / `.helix` 的祖先目录；未找到则回退到 CWD）。

### 4.2 Picker 顶部标题栏展示
在 `helix-term/src/ui/picker.rs` 中为 `Picker` 增加可选标题渲染能力（绘制于 `Block::bordered()` 顶部边框上），File Picker 与 Global Search 均必须展示当前搜索模式与根目录路径：

- **路径格式化**：
  - 若路径位于用户主目录 `$HOME` 下，折叠前缀为 `~`（例如 `~/Projects/helix-hx`）。
  - 若终端宽度较窄，按可用宽度对路径左侧做截断（保留目录尾部关键路径，如 `…/Projects/helix-hx`）。
- **标题格式示例**：
  - `<Space>ff`：`Files (CWD): ~/Projects/helix-hx`
  - `<Space>fF`：`Files (Root): ~/Projects/helix-hx`
  - `<Space>sg`：`Grep (CWD): ~/Projects/helix-hx`
  - `<Space>sG`：`Grep (Root): ~/Projects/helix-hx`
  - 当开启过滤热切换开关时，在标题后附加紧凑状态标签（见第 5 节）。

---

## 5. 需求四：Picker 内过滤规则实时热切换

### 5.1 交互规范
仅在 **File Picker**（`<Space>ff` / `<Space>fF` / `<Space><Space>`）与 **Global Search**（`<Space>sg` / `<Space>sG` / `<Space>/`）激活时生效：

| 快捷键 | 开关项 | 默认状态 | 开启后行为 |
| :--- | :--- | :--- | :--- |
| **`Alt-h`** | 隐藏文件（Hidden） | 关闭（跳过 `.` 开头文件/目录） | 取消 `hidden` 忽略，包含 `.env`、`.github/` 等隐藏文件与目录；**但无论开关状态如何，始终强制排除 `.git/` 目录**（避免扫描海量 Git 对象）。 |
| **`Alt-i`** | 忽略文件（Ignored） | 关闭（遵循 `.gitignore` 等） | 取消 `git_ignore`、`git_global`、`git_exclude`、`ignore`、`parents` 过滤，可搜到 `target/`、`node_modules/` 等被忽略文件（仍排除 `.git/` 及二进制文件）。 |

### 5.2 核心体验约束
1. **实时热切换**：在 Picker 打开状态下按 `Alt-h` 或 `Alt-i`，**保留当前输入框中的搜索词**，递增 Picker 版本号中止旧扫描任务，清空旧候选项并用新过滤配置立即重新扫描与匹配。
2. **状态实时反馈**：标题栏同步追加当前开启的标签：
   - 默认（均关闭）：`Files (CWD): ~/Projects/helix-hx`
   - 仅开隐藏：`Files (CWD): ~/Projects/helix-hx [+hidden]`
   - 仅开忽略：`Grep (CWD): ~/Projects/helix-hx [+ignored]`
   - 两者均开：`Grep (CWD): ~/Projects/helix-hx [+hidden +ignored]`
3. **作用域为临时生效**：开关状态仅存于当前 `Picker` 实例内；关闭 Picker 后下次重新打开时，自动恢复为默认过滤状态（读取 `config.file_picker` 默认值）。
4. **不影响 `last_picker` 以外的其他 Picker**：符号搜索、Buffer 搜索、诊断搜索等非文件类 Picker 按 `Alt-h` / `Alt-i` 保持无副作用。

### 5.3 推荐技术实现要点
- **`Picker` 扩展（`helix-term/src/ui/picker.rs`）**：
  - 增加 `title_fn`（或动态标题生成回调，接收 `&D` 返回 `String`），在 `render_picker` 中渲染至顶部边框。
  - 增加可选的按键扩展回调或专门的 `toggle_filter` 回调（支持 `Alt-h` / `Alt-i`），触发时：
    - 切换 `Picker` 自定义数据中的 `show_hidden: bool` / `show_ignored: bool`；
    - 调用内部刷新方法：递增 `self.version` 终止旧后台注入线程、`self.matcher.restart(false)` 清空旧条目、重置 `self.cursor = 0`，并重新启动文件遍历或 `dynamic_query`（保留当前 `self.prompt.line()`）。
- **File Picker 重构（`helix-term/src/ui/mod.rs`）**：
  - 将 `WalkBuilder` 遍历逻辑抽成可复用的 `spawn_file_walk(root, file_picker_config, show_hidden, show_ignored, injector)` 函数，供首次打开与 `Alt-h`/`Alt-i` 热刷新共用。
  - 在 `filter_picker_entry` 中**无条件跳过目录名为 `.git` 的目录**（当 `entry.file_name() == ".git"` 且为目录时返回 `false`），确保开启 `Alt-h` 或 `Alt-i` 时不会误扫 `.git/objects/`。
- **Global Search 重构（`helix-term/src/commands.rs`）**：
  - 将 `global_search` 拆分为 `global_search_in(cx, root, root_label)`，供 `global_search`（CWD）与 `global_search_in_workspace`（Root）复用。
  - `GlobalSearchConfig` 中通过 `AtomicBool`（或 `Arc<Mutex<...>>`）持有临时的 `show_hidden` / `show_ignored` 状态，热切换时翻转标志并重新触发 `handle_prompt_change` 对应的 `dynamic_query`（若搜索框非空则立即重搜，空则仅更新标题标签）。
  - 同样在 `WalkBuilder` 的 `filter_entry` 中无条件排除 `.git` 目录。

---

## 6. 文档同步要求

代码实现完成后，必须同步更新以下文档（遵循 `AGENTS.md` 维护约束）：
1. **[CHEATSHEET.md](../CHEATSHEET.md)**：
   - 更新第 4 节 `<Space>` Leader 快捷键表（修正 `<Space>ff`/`fF` 的根目录说明，新增 `<Space>sg`/`sG`/`ss`/`sS`/`sd`/`sD`，移除 `<Space>fg`/`fs`/`fS`）。
   - 新增 Picker 快捷键说明（包含 `Alt-h` 切换隐藏文件、`Alt-i` 切换忽略文件、`Ctrl-t` 开关预览等）。
2. **[AGENTS.md](../AGENTS.md)**：
   - 在架构地图中补充 `vim.rs` 的行内光标边界约束说明与 `picker.rs` 的标题栏及热切换能力说明。

---

## 7. 验收与测试清单

1. **编译与单元测试**：
   - `cargo check --bin hx` 零错误。
   - `cargo test -p helix-term --lib` 全部通过（建议为行内光标钳制逻辑补充单元测试，覆盖空行、单字符行、多字节字符行、无尾随换行符行）。
2. **端到端交互冒烟测试（Python `pty`）**：
   - **光标边界**：打开多行含中文/空行的测试文件，验证 Normal 下 `l` 不落在 `\n` 且不跨行、`h` 不跨行、`j`/`k` 从长行到短行不落在 `\n`；Visual `v` 下 `h`/`l` 不跨行；Insert 模式下 `a`/`A` 与行尾输入正常、`jk`/`Esc` 退回 Normal 位置正确。
   - **键位与根目录**：在 Git 仓库的子目录中启动 `hx`，验证 `<Space>ff` 与 `<Space>sg` 标题显示 `(CWD)` 且仅搜子目录；`<Space>fF` 与 `<Space>sG` 标题显示 `(Root)` 且搜仓库根目录；`<Space>ss`/`sS`/`sd`/`sD` 正常唤起对应 Picker；旧键 `<Space>fg`/`fs`/`fS` 不再触发。
   - **热切换**：在含 `.env`（隐藏）与 `.gitignore` 忽略目录的测试目录中，验证 `<Space>ff` 和 `<Space>sg` 默认不显示这些文件；输入关键词后按 `Alt-h` 立即出现 `.env` 且标题出现 `[+hidden]`，且不出现 `.git/` 内部文件；按 `Alt-i` 立即出现被忽略文件且标题出现 `[+ignored]`；关闭后重开自动恢复默认状态。
3. **单二进制脱离工作区验收**：
   - `cargo build --release --bin hx` 并按 `AGENTS.md` 第 4.3 节执行 `/tmp/hx-verify --health rust` 与 `ldd` 检查。
