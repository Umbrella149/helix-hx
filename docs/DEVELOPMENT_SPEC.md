# `helix-hx` v1.0 开发规格说明书（Development Specification）

> **文档定位**：本文档是根据用户最终确认的偏好清单（[PREFERENCES.md](./PREFERENCES.md)）与实机试用反馈整理出的**可执行工程规格书**。
> 下一位接手开发的 Agent 应严格以本文档为单一事实来源（Single Source of Truth），按里程碑顺序实现全部需求，并在完成后通过文末的验收测试清单。

---

## 0. 项目目标与核心约束

1. **真·单二进制自包含**：最终 Release 产物为单个可执行文件 `hx`，不依赖外部 `runtime/` 目录（Tree-sitter 语法库静态链接、`queries/*.scm` 与主题静态嵌入），拷贝至其他同架构 Linux 机器即可直接运行。
2. **Neovim / LazyVim 一致性**：操作模型、视觉反馈、窗口切换、剪贴板行为均以本文档确定的习惯为准，不保留与用户习惯冲突的 Helix 遗留行为。
3. **配置隔离与轻度可配**：默认零配置开箱即用；读取独立配置目录 `~/.config/helix-hx/config.toml`（不与上游 `~/.config/helix` 冲突），并支持在其中简洁指定各语言使用的 LSP 及可执行文件路径。

---

## 1. 详细功能需求与修改点

### M1. 修复 Insert 模式选区高亮 & 基础编辑选项

#### 1.1 修复从 Normal 进入 Insert 时的异常“选区高亮” Bug（高优先级）
- **现象**：从 Normal 模式按 `i`/`a`/`I`/`A`/`o`/`O` 进入 Insert 模式并输入字符时，从进入点到当前光标之间会出现类似 Visual 选区的灰色背景高亮（Helix 原生在 Insert 模式下保留了选区 anchor 并在渲染时绘制 `ui.selection.primary`）。
- **目标行为**：Insert 模式下**绝不显示选区高亮**，仅显示竖线（Bar）光标。
- **建议修改点**：
  - `helix-term/src/ui/editor.rs`：渲染选区高亮时，当 `editor.mode() == Mode::Insert` 跳过 `ui.selection.primary` / `ui.selection` 覆盖绘制（或在 `commands::insert` 每次插入字符后保持 `Selection` 折叠为点选区，确保视觉上无任何选区背景）。

#### 1.2 编辑默认项调整
- **文件**：`helix-view/src/editor.rs`（`Config::default()`）
  - `auto_pairs`: `AutoPairConfig::Enable(false)`（关闭自动括号配对）
  - `continue_comments`: `false`（关闭回车/`o`/`O` 自动延续注释）
  - `rainbow_brackets`: `true`（默认开启彩虹括号）
  - `line_number`: `LineNumber::Relative`（保持）
  - `cursorline`: `true`（保持）
  - `bufferline`: `BufferLine::Always`（保持）
  - `scrolloff`: `5`（保持）
  - `popup_border`: `PopupBorderConfig::All`（保持）
  - `auto_info`: `true`（保持）
  - `auto_format`: `true`（保存时自动格式化，保持）
  - `trim_trailing_whitespace`: `false`（保持）
  - `auto_save.focus_lost`: `false`（保持）
  - `cursor_shape`: Normal = `Block`, Select = `Underline`, Insert = `Bar`（保持）
- **插入模式退出**：保持 `Esc`、`jk`、`jj` 退出插入模式并左移光标 1 格（`vim_exit_insert_mode`）。

---

### M2. 真正的 Vim Visual-Line (`V`)、Visual-Block (`Ctrl-v`) 与范围正则替换 (`:s`)

#### 2.1 Visual-Line 模式（`V`）
- **问题**：当前 `V` 只是初始选中当前行，按 `j`/`k` 会退化为字符级扩展，无法完整选中多行。
- **目标行为**：
  - 在 `Editor` 或 `EditorView` 中记录 `VisualKind { None, Char, Line, Block }`（并在退出 Select 模式时自动重置为 `None`）。
  - 处于 `VisualKind::Line` 时：
    - 记录起始锚点行 `anchor_line`。
    - 任何移动命令（`j`/`k`/`G`/`gg`/方向键/`Ctrl-d`/`Ctrl-u` 等）执行后，自动将选区规整为 `[min(anchor_line, cursor_line) 的行首 .. max(anchor_line, cursor_line) 的行尾（含换行符）]`。
    - 无论向上还是向下移动，起止行之间的所有行都**完整高亮选中**。
    - 操作符 `d`/`c`/`y`/`>`/`<`/`gc` 均按整行生效。

#### 2.2 Visual-Block 列块模式（`Ctrl-v`）
- **目标行为**：
  - Normal 模式下按 `Ctrl-v` 进入列块选择模式（`VisualKind::Block`），记录起始 `(anchor_row, anchor_col)`。
  - 移动 `h`/`j`/`k`/`l` 时，利用 Helix 原生多光标（`Selection` 包含每一行的矩形列范围 `Range`），实时形成矩形列选区。
  - 支持列块编辑：
    - `I`：在列块每一行的左边界同时进入多光标插入；
    - `A`：在列块每一行的右边界同时进入多光标插入；
    - `d` / `x`：删除矩形列块内容（不覆盖系统剪贴板）；
    - `c`：删除矩形列块并在每一行同时进入多光标插入；
    - `y`：复制列块内容到系统剪贴板。

#### 2.3 选区与全文 Vim 正则替换（`:s/pat/rep/flags`）
- **目标行为**：
  - 在 `helix-term/src/commands/typed.rs` 中支持 Vim 风格替换命令：
    - `:s/pattern/replacement/` 与 `:s/pattern/replacement/g`（支持 `i` 忽略大小写、`g` 全局替换，也支持自定义分隔符如 `:s#old#new#g`）。
    - `:%s/pattern/replacement/g`：全文正则替换。
    - `:'<,'>s/pattern/replacement/g`（或在 Visual / Visual-Line / Visual-Block 模式下按 `:` 直接输入 `s/pattern/replacement/g`）：**仅在当前选中的行/选区范围内**执行正则替换，替换完成后退出 Visual 模式。
  - 建议在 Visual 模式下按 `:` 进入命令行时，保留当前选区范围供 `:s/...` 直接作用，并在命令行提示或预填 `'<,'>`。

---

### M3. Vim 操作符、剪贴板隔离、点重复 (`.`) 与搜索行为

#### 3.1 剪贴板与寄存器严格隔离（高优先级）
- **核心原则**：**删除操作绝不污染系统剪贴板**。
  - **写入系统剪贴板 (`+`)**：仅限显式复制操作 `y`、`yy`、`Y`（复制到行尾 `y$`）、Visual `y`（无桌面剪贴板时保持已实现的内存降级）。
  - **不写入系统剪贴板**：所有删除与修改操作（`d`、`dd`、`x`、`X`、`c`、`cc`、`C`、`s`、`S`、Visual `d`/`x`/`c`）均使用内部无名寄存器或黑洞寄存器（`_` / `"`），**绝不覆盖 `+`**。
  - **Visual 粘贴 (`p` / `P`)**：在 Visual 模式下选中内容后按 `p` 替换选区，**不把被替换掉的旧文本写回剪贴板**（方便连续多次粘贴同一份内容）。
  - **粘贴后光标位置**：`p` / `P` 粘贴完成后，光标停在**粘贴内容的末尾**。

#### 3.2 键位清理与 `.` 点重复增强
- **移除不需要的移动键**：解绑 `f`/`t`/`F`/`T`、`;`/`,`、`{`/`}`（Normal 与 Select 模式均解绑，保持键位干净）。
- **`.`（点重复）增强**：
  - 在 `EditorView` 中记录最近一次 Vim 编辑动作（`LastVimAction`：包括 `dd`、`dw`、`ciw`、`>>`、`<<`、`gcc`、`x`、`X`、`r<ch>`、`~`、`J`、以及 `c` + 插入文本的完整复合修改）。
  - Normal 模式按 `.` 时完整重放该动作（支持前置计数如 `3.`）。
- **Surround**：保持 Helix 原生 `ms` / `mr` / `md`。
- **Text Objects**：保持现有集合（`iw`/`aw`/`iW`/`aW`/`ip`/`ap`、引号/括号、`if`/`af`/`ic`/`ac`/`ia`/`aa`）。

#### 3.3 搜索与 `:noh`
- 保持 `/`、`?` 正则搜索、智能大小写、循环搜索。
- **不自动清除高亮**：按 `Esc` 不清除搜索高亮；新增 `:noh`（及别名 `:nohlsearch`）命令手动清除搜索高亮。
- **`n` / `N` 行为**：
  - `n` 始终向下（Forward）查找下一个匹配；
  - `N` 始终向上（Backward）查找上一个匹配（不受最初按 `/` 还是 `?` 影响）；
  - 每次 `n` / `N` 跳转后**自动将匹配行居中屏幕（`align_view_center` / `zz`）**。

---

### M4. LSP 诊断、补全、Inlay Hints 与配置化 LSP

#### 4.1 诊断信息展示（修复图片 1 反馈）
- **Gutter 左侧图标**：开启。
- **代码波浪线 / 下划线**：开启。
- **行尾虚拟文本（`end-of-line-diagnostics`）**：`DiagnosticFilter::Enable(Severity::Hint)`（显示全部级别）。
- **光标行下方自动展开诊断（`inline-diagnostics`）**：**完全关闭**（`cursor_line: DiagnosticFilter::Disable`, `other_lines: DiagnosticFilter::Disable`），彻底杜绝代码行上下跳动。
- **手动浮窗查看当前行诊断**：
  - Normal 模式下 **`D`（`Shift+d`）** 弹出浮窗，完整显示当前行所有诊断信息（严重级别、来源、完整消息）；按 `Esc` 或移动光标自动关闭。
  - *注意*：`D` 绑定为诊断浮窗后，删除至行尾使用 `d$`。

#### 4.2 补全菜单键位改造
- 触发长度保持 2 字符，文档预览弹窗保持开启。
- **导航键**：仅使用 `Ctrl-n` / `Ctrl-p` 及上下方向键；**禁止 `Tab` / `Shift-Tab` 用于上下选择补全项**。
- **确认键**：**仅使用 `Ctrl-y` 确认补全**；**禁止 `Enter` 确认补全**（补全菜单打开时按 `Enter` 应关闭菜单并正常换行，避免误选）。
- **修改点**：`helix-term/src/ui/completion.rs`（事件处理）与 `helix-term/src/ui/editor.rs`（line 1523 附近补全事件转发逻辑）。

#### 4.3 Inlay Hints 开关
- 默认关闭；新增命令 `toggle_inlay_hints` 绑定到 **`<Space>uh`**，一键切换当前编辑器的 `lsp.display_inlay_hints`。

#### 4.4 独立配置目录 `~/.config/helix-hx/` 与简洁 LSP 配置
- **配置目录隔离**：
  - 修改 `helix-loader/src/lib.rs` 中 `config_dir()`（以及可选 `cache_dir()`/`data_dir()`），将目录名由 `"helix"` 改为 **`"helix-hx"`**（即读取 `~/.config/helix-hx/config.toml` 与 `~/.config/helix-hx/languages.toml`）。
  - 无配置文件时 100% 使用内置默认，零报错。
- **在 `~/.config/helix-hx/config.toml` 中支持简洁 LSP 覆盖**：
  - 允许用户在 `config.toml` 中直接写类似如下配置来指定语言使用的 LSP 及路径（无需复制整份 `languages.toml`）：
    ```toml
    [lsp_overrides.python]
    command = "/usr/local/bin/basedpyright-langserver"
    args = ["--stdio"]

    [lsp_overrides.typescript]
    command = "/home/user/.local/bin/vtsls"
    args = ["--stdio"]
    ```
  - 启动加载语言配置时，将 `config.toml` 中的 `lsp_overrides` 自动合并覆盖到对应语言的 `language-server` 配置中。

---

### M5. 统一空间窗口导航 & 焦点边框高亮（修复图片 3 反馈）

#### 5.1 统一 `Ctrl-h / j / k / l` 空间导航
- **文件树 ↔ 编辑区**：
  - 编辑区按 `Ctrl-h` 时：先尝试切换到左侧相邻编辑分屏；若当前已是**最左侧编辑分屏**且左侧文件树可见，则**自动将焦点切入文件树**！
  - 文件树按 `Ctrl-l` 时：焦点切回编辑区（保持文件树打开）。
- **底部终端 ↔ 编辑区**：
  - 编辑区按 `Ctrl-j` 时：先尝试切换到下方相邻编辑分屏；若当前已是**最底部编辑分屏**且底部终端可见，则**自动将焦点切入底部终端**！
  - 底部终端按 `Alt-e` 切回编辑区，`Ctrl-\` 隐藏终端（保持默认，不占用终端内的 `Ctrl-k`）。
- **焦点边框视觉高亮**：
  - 文件树右侧分割线、底部终端顶部分割线、编辑区多窗口分割线均根据当前焦点状态区分配色（聚焦面板使用主题高亮色 + 加粗标题，非聚焦面板使用低对比度 `ui.window` 边框）。

---

### M6. 左侧文件树升级（纯开关 + Nerd Font + Git 状态）

- **`<Space>e` 行为**：改为**纯开关**（可见则隐藏；隐藏则打开并聚焦）。
- **打开文件后**：焦点回到编辑区，文件树保持打开（保持默认）。
- **隐藏文件**：仅隐藏 `.` 开头文件（`H` 切换），不额外硬隐藏 `target`/`node_modules`（保持）。
- **Nerd Font 图标**：
  - 目录展开/折叠图标（如 `` / ``）与常见文件类型 Nerd Font 图标（Rust ``、C ``、C++ ``、Zig ``、Python ``、TS ``、JS ``、Go ``、Lua ``、JSON ``、TOML ``、YAML ``、Markdown ``、Shell ``、Docker ``、Git ``、默认文件 `󰈙` 等）。
- **Git 状态标记与着色**：
  - 刷新文件树时执行轻量 `git status --porcelain`（异步或快速同步缓存），在文件名右侧/颜色上标注 `M`（修改-黄）、`?`（未跟踪-绿）、`A`（暂存-绿）、`D`（删除-红）、`R`（重命名-蓝），并在其父目录显示改动指示。
- **默认宽度**：保持 30 列（`+`/`-` 可调）。

---

### M7. 会话分屏布局保存 & 扩展内置语言

#### 7.1 会话保存与恢复增强（含分屏布局）
- **文件**：`helix-term/src/commands/session.rs`
- 退出时自动保存，启动无参数不自动恢复，保持 `<Space>qs` / `<Space>ql` / `<Space>qw` 手动恢复/保存。
- **新增分屏布局持久化**：
  - 序列化 `editor.tree` 的分屏结构（`Horizontal` / `Vertical` 容器树 + 叶子节点对应的文件路径与光标行列），恢复时重建完整的分屏布局并聚焦原活跃窗口。

#### 7.2 扩展静态内置 Tree-sitter 语法
- 在现有 24 种语法基础上，拉取并静态编入以下 8 种语言（共 32 种）：
  - `go`、`lua`、`sql`、`nix`、`cmake`、`vue`、`svelte`、`proto`
- 同步将它们的 `runtime/queries/<lang>`（及任何 `; inherits:` 依赖目录）纳入 `helix-loader/build.rs` 的静态嵌入列表。
- 检查最终 Release 单二进制体积（建议在 `Cargo.toml` Release 配置中开启 `strip = true` 以控制体积，目标控制在 ~50–65 MB 以内）。

---

## 2. 验收测试清单（交付前必须全部通过）

在**脱离工作区**的纯净环境（复制到 `/tmp`，`HOME=/tmp/empty`，`HELIX_RUNTIME=/tmp/none`）中验证：
1. **单二进制健康检查**：全部 32 种内置语言 `--health <lang>` 均显示 `Tree-sitter parser: ✓` 与 `Highlight queries: ✓`，`ldd` 仅依赖系统基础库。
2. **Insert 模式无选区高亮**：进入 Insert 输入文本，验证无异常选区背景。
3. **编辑与剪贴板隔离**：
   - `auto_pairs` 与 `continue_comments` 关闭生效；
   - `V` + `k`/`j` 完整选中多行；
   - `Ctrl-v` 列块选择 + `I`/`d` 生效；
   - 选区 `:'<,'>s/old/new/g` 与全文 `:%s/old/new/g` 正则替换生效；
   - `yy` 写入 `+` 后执行 `dd`/`x`/`ciw`/Visual `p`，验证 `+` 剪贴板内容未被覆盖；
   - `.` 可重复 `dd`/`dw`/`ciw`/`gcc`。
4. **搜索与诊断与补全**：
   - `n`/`N` 自动居中且方向固定，`:noh` 清除高亮；
   - 光标移至诊断行不自动展开多行诊断，按 `D` 弹出诊断浮窗；
   - 补全菜单按 `Enter` 正常换行不误选，按 `Ctrl-y` 确认补全，`Tab`/`S-Tab` 不切换补全项；
   - `<Space>uh` 切换 Inlay Hints。
5. **统一窗口导航 & 文件树 & 会话**：
   - `<Space>e` 纯开关文件树，编辑区最左窗口 `Ctrl-h` 切入文件树，`Ctrl-l` 切回编辑区；
   - 底部终端可见时最底编辑窗 `Ctrl-j` 切入底部终端；
   - 文件树显示 Nerd Font 图标与 Git 状态标记；
   - 多分屏退出后 `<Space>qs` 完整恢复文件、光标与分屏布局。
6. **独立配置与 LSP 覆盖**：
   - 读取 `~/.config/helix-hx/config.toml`（忽略 `~/.config/helix`），验证 `[lsp_overrides.<lang>]` 可正确覆盖 LSP 路径。
