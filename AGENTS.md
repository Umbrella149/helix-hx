# AGENTS.md — AI 长期维护指南（`helix-hx`）

本文档面向负责开发、调试与长期维护 `helix-hx` 的 AI Agent。任何新会话接手本项目时，请先阅读本文件与 [CHEATSHEET.md](./CHEATSHEET.md)。

---

## 1. 项目定位与核心原则

`helix-hx` 是基于上游 [Helix](https://github.com/helix-editor/helix) 源码深度定制的个人终端编辑器，追求：
1. **单二进制、极致自包含**：最终产物为单个可执行文件 `hx`，静态链接精选 Tree-sitter 语法库、静态嵌入 `queries/*.scm` 与主题，**不依赖外部 `runtime/` 目录**，免疫系统包更新。
2. **深度贴合 Neovim / LazyVim 肌肉记忆**：交互细节、快捷键与默认配置以 [CHEATSHEET.md](./CHEATSHEET.md) 为准。
3. **低维护成本与高稳定性**：改动尽量模块化、集中于独立文件，避免对 Helix 核心数据结构做不必要的侵入式重构。

---

## 2. 仓库定制架构地图

| 路径 | 职责说明 |
| :--- | :--- |
| `helix-loader/build.rs` | 并行编译 32 种精选 Tree-sitter C/C++ 语法，使用 `ld -r` + `objcopy --keep-global-symbol` 消除 C 符号冲突并打包为 `libembedded_grammars.a`；同时扫描 `runtime/queries/` 生成 59 个查询目录的 `embedded_queries.rs` |
| `helix-loader/src/grammar.rs` | 优先加载静态嵌入的 Tree-sitter 语法与 queries，缺失时回退到动态 `.so` / 磁盘文件 |
| `helix-loader/src/lib.rs` | 配置/缓存/数据目录隔离至 `~/.config/helix-hx`、`~/.cache/helix-hx`、`~/.local/share/helix-hx` |
| `helix-loader/src/config.rs` | 加载语言配置并自动合并 `~/.config/helix-hx/config.toml` 中的 `[lsp_overrides.<lang>]` |
| `helix-view/src/theme.rs` | 静态嵌入 `catppuccin_mocha`（默认）、`catppuccin_frappe`、`tokyonight` 主题 |
| `helix-view/src/editor.rs` | 内置默认配置（关闭 `continue_comments`/行下 `inline_diagnostics`，开启 `auto_pairs`/`rainbow_brackets`/相对行号/Bufferline，补全延迟 `completion_timeout=50ms`、`completion_trigger_len=1`），维护 `VisualKind`、`LastVimEdit` 与 `search_highlight_active` |
| `helix-view/src/tree.rs` | 分屏容器树及 `LayoutSnapshot` 序列化/重建能力（支撑会话分屏布局持久化） |
| `helix-view/src/register.rs` | 剪贴板寄存器读写；无桌面剪贴板（headless/SSH）时自动降级到内存寄存器，不阻断编辑 |
| `helix-term/build.rs` | 跳过上游动态 `.so` 语法构建（改由 `helix-loader` 静态嵌入） |
| `helix-term/src/config.rs` | 默认主题与配置加载逻辑（兼容 `lsp_overrides` 字段） |
| `helix-term/src/keymap/default.rs` | Vim + LazyVim 默认键位映射（Normal / Visual / Insert） |
| `helix-term/src/commands/vim.rs` | Vim Operator-Pending 引擎、Vim 行内光标边界约束（Normal/Visual `h`/`l`/`j`/`k` 不落 `\n` 且不跨行）、Visual-Line/Visual-Block、剪贴板隔离粘贴、`.` 点重复回放、`D` 当前行诊断浮窗、`<Space>uh` Inlay Hints 开关 |
| `helix-term/src/commands/typed.rs` | Vim `:s` / `:%s` / `:'<,'>s` 正则替换（Visual 模式自动预填 `'<,'>`）与 `:noh` 清除搜索高亮 |
| `helix-term/src/commands/session.rs` | 保分屏关闭 Buffer（`<Space>bd`/`bD`/`bo`）与含完整分屏布局树 + 光标位置的项目会话保存/恢复（`<Space>qs`/`ql`/`qw`） |
| `helix-term/src/ui/completion.rs` | 补全菜单键位（仅 `Ctrl-n`/`Ctrl-p`/方向键导航、仅 `Ctrl-y` 确认、`Enter`/`Tab` 防误选） |
| `helix-term/src/ui/picker.rs` | Picker 顶部边框动态标题渲染（CWD/Root 路径折叠与左截断）及 File Picker / Global Search 实时过滤热切换（`Alt-h` 隐藏文件 / `Alt-i` 忽略文件） |
| `helix-term/src/ui/file_tree.rs` | 左侧停靠式文件树侧边栏（`<Space>e` 纯开关、Nerd Font 图标、实时 Git 状态标记） |
| `helix-term/src/ui/terminal.rs` | 基于 POSIX `openpty` + `vt100` 的双形态内置 PTY 终端（浮窗 `<Space>tt` / 底部 `<Space>th`） |
| `helix-term/src/ui/editor.rs` | Insert 模式零选区高亮、搜索匹配常驻高亮、`Ctrl-h/j/k/l` 跨面板统一空间导航与焦点高亮边框 |
| `languages.toml` | `use-grammars = { only = [...] }` 控制拉取与静态嵌入的 32 种语法集合 |
| `Cargo.toml` | `[profile.release]` 开启 `lto = "thin"` 与 `strip = true`，控制单二进制体积 |
| `rust-toolchain.toml` | 使用本机 `stable` 工具链（避免触发旧版工具链下载） |

---

## 3. 文档体系与维护规范

- **`README.md`**：面向用户的项目总览、构建安装方式与文档索引。
- **`CHEATSHEET.md`**：面向用户的日常快捷键、命令与配置速查表。
- **`AGENTS.md`**（本文件）：面向 AI 的架构地图、构建命令、不变量与维护规范。

**维护约束**：
- 每次修改快捷键、默认配置或新增功能后，必须同步更新 `CHEATSHEET.md`；若涉及架构或新增定制模块，同步更新 `AGENTS.md`。

---

## 4. 常用构建、语法扩展与验证命令

### 4.1 快速检查与构建
```bash
# 快速类型与编译检查（增量仅 2~3 秒）
cargo check --bin hx

# 运行单元测试
cargo test -p helix-term --lib

# 构建发布版单二进制（产物位于 target/release/hx）
cargo build --release --bin hx
```

### 4.2 新增静态嵌入 Tree-sitter 语法的步骤
1. 在 `languages.toml` 顶部的 `use-grammars = { only = [...] }` 中加入目标 `grammar_id`。
2. 拉取语法源码到 `runtime/grammars/sources/`：
   ```bash
   cargo build -p helix-loader --bin hx-loader
   CARGO_MANIFEST_DIR="$PWD/helix-loader" ./target/debug/hx-loader
   ```
3. 检查目标语言的 `runtime/queries/<lang>/*.scm` 是否包含 `; inherits: <parent>`，将目标语言及所有被继承的 query 目录加入 `helix-loader/build.rs` 的 `EMBEDDED_QUERY_DIRS`，并将 `(grammar_id, subpath)` 加入 `EMBEDDED_GRAMMARS`。
4. 重新执行 `cargo build --release --bin hx` 并运行下方的脱离工作区健康检查。

### 4.3 脱离工作区的单二进制验收测试（每次发布前必跑）
```bash
cp target/release/hx /tmp/hx-verify
mkdir -p /tmp/hx-empty-home

# 1. 验证无外部 runtime/ 与无 ~/.config 时，所有目标语言语法与高亮均正常
HOME=/tmp/hx-empty-home HELIX_RUNTIME=/tmp/hx-nonexistent /tmp/hx-verify --health rust

# 2. 检查动态库依赖（应仅包含系统基础 libc/libm/libstdc++/libgcc_s）
ldd /tmp/hx-verify

rm -f /tmp/hx-verify
```
交互行为（`jk`/`jj`、`V`、`Ctrl-v`、`:s`、剪贴板隔离、补全、文件树、PTY 终端）应通过 Python `pty` 脚本做端到端冒烟验证。

---

## 5. 关键工程不变量（绝对不要破坏）

1. **禁止引入运行时外部文件硬依赖**：`hx` 拷贝到无 `runtime/`、无 `~/.config` 的机器上必须零报错启动且所有内置语言高亮正常。
2. **禁止让剪贴板失败阻断编辑操作**：在无 X11/Wayland 的 SSH/容器环境中，写系统剪贴板失败必须静默降级到内存寄存器，绝不能导致 `d`/`c`/`y`/`x` 失效。
3. **禁止 C 语法符号冲突**：所有静态编译的 Tree-sitter 语法必须经过 `ld -r` + `objcopy --keep-global-symbol=tree_sitter_<sym>` 处理后再归档进 `libembedded_grammars.a`。
4. **不要提交 `runtime/grammars/sources/`**：语法源码体积大且可由 `hx-loader` 确定性复现（`.gitignore` 已忽略）；构建前若 `runtime/grammars/sources/` 为空，需先运行 `hx-loader` 拉取。
