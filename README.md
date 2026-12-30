# helix-hx

基于 [Helix](https://github.com/helix-editor/helix) 源码深度定制的个人终端代码编辑器。

**设计目标**：
- **单二进制、开箱即用**：所有精选语言的 Tree-sitter 语法库静态链接、`queries` 与主题静态嵌入，拷贝单个 `hx` 二进制到其他同架构 Linux 机器即可运行，无需维护插件或外部 `runtime/`，免疫系统包更新。
- **深度贴合 Neovim / LazyVim 习惯**：内置 Vim Operator-Pending 编辑模型、Visual-Line / Visual-Block、`:s` 正则替换、剪贴板隔离、LazyVim `<Space>` Leader 键位、统一空间窗口导航。
- **内置刚需组件**：左侧停靠式文件树侧边栏（`<Space>e`）、双形态内置 PTY 终端（浮窗 `<Space>tt` / 底部 `<Space>th`）、保分屏 Buffer 管理与项目级会话持久化。
- **配置隔离**：默认零配置即用，可选读取 `~/.config/helix-hx/config.toml`（不干扰上游 Helix）。

---

## 快速构建与安装

```bash
# 1. 拉取精选 Tree-sitter 语法源码（仅首次或增删语言时需要）
cargo build -p helix-loader --bin hx-loader
CARGO_MANIFEST_DIR="$PWD/helix-loader" ./target/debug/hx-loader

# 2. 构建自包含 Release 单二进制
cargo build --release --bin hx

# 3. 安装到 PATH（仅需拷贝这一个文件）
cp target/release/hx ~/.local/bin/hx
```

---

## 项目文档导航

| 文档 | 说明 |
| :--- | :--- |
| [CHEATSHEET.md](./CHEATSHEET.md) | 日常快捷键与功能速查表 |
| [docs/DEVELOPMENT_SPEC.md](./docs/DEVELOPMENT_SPEC.md) | v1.0 完整开发规格书与验收清单 |
| [docs/PREFERENCES.md](./docs/PREFERENCES.md) | 行为偏好与键位确认清单（需求源） |
| [AGENTS.md](./AGENTS.md) | AI 长期维护指南、架构地图与构建验收规范 |

---

## 致谢与协议

本项目基于 [helix-editor/helix](https://github.com/helix-editor/helix) 修改，沿用上游 **MPL-2.0** 开源协议。
