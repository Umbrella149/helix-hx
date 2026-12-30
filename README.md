# helix-hx

基于 [Helix](https://github.com/helix-editor/helix) 源码深度定制的个人终端代码编辑器（**v1.0**）。

**核心特性**：
- **真·单二进制自包含**：静态链接 **32 种**精选语言的 Tree-sitter 语法库（含 Rust / C / C++ / Zig / Go / Python / TS / JS / Lua / SQL / Nix / CMake / Vue / Svelte / Protobuf 等），静态嵌入 59 个 `queries` 目录与 3 套主题（默认 `catppuccin_mocha`），拷贝单个 `hx` 文件到其他同架构 Linux 机器即可零配置运行，不依赖外部 `runtime/`。
- **深度贴合 Neovim / LazyVim 习惯**：Insert 模式零选区高亮、Operator-Pending 操作符、完整 Visual-Line (`V`) / Visual-Block (`Ctrl-v`)、选区与全文 `:s` 正则替换、删除/粘贴与系统剪贴板 `+` 严格隔离、增强 `.` 点重复、搜索常驻高亮与 `:noh`、补全菜单 `Ctrl-y` 确认（`Enter`/`Tab` 防误选）、`D` 当前行诊断浮窗、`<Space>uh` Inlay Hints 开关。
- **内置刚需面板与统一空间导航**：左侧文件树（`<Space>e` 纯开关、Nerd Font 图标、实时 Git 状态标记）、双形态内置 PTY 终端（浮窗 `<Space>tt` / 底部 `<Space>th`）、跨面板 `Ctrl-h/j/k/l` 空间焦点导航与聚焦边框高亮、保分屏 Buffer 管理及含完整分屏布局树与光标位置的项目会话持久化（`<Space>qs`/`ql`/`qw`）。
- **配置隔离与简洁 LSP 覆盖**：默认零配置即用，读取独立目录 `~/.config/helix-hx/config.toml`（不干扰上游 `~/.config/helix`），支持 `[lsp_overrides.<lang>]` 一键指定语言服务器路径与参数。

---

## 快速构建与安装

```bash
# 1. 拉取 32 种精选 Tree-sitter 语法源码（仅首次或增删语言时需要）
cargo build -p helix-loader --bin hx-loader
CARGO_MANIFEST_DIR="$PWD/helix-loader" ./target/debug/hx-loader

# 2. 构建自包含 Release 单二进制（约 51 MB，已开启 thin LTO 与 strip）
cargo build --release --bin hx

# 3. 安装到 PATH（仅需拷贝这一个文件）
cp target/release/hx ~/.local/bin/hx
```

---

## 文档导航

| 文档 | 说明 |
| :--- | :--- |
| [CHEATSHEET.md](./CHEATSHEET.md) | v1.0 快捷键、命令与 `lsp_overrides` 配置速查表 |
| [AGENTS.md](./AGENTS.md) | 架构地图、构建与语法扩展规范、单二进制验收命令 |

---

## 致谢与协议

本项目基于 [helix-editor/helix](https://github.com/helix-editor/helix) 修改，沿用上游 **MPL-2.0** 开源协议。
