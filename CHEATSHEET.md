# 专属 Helix (`hx`) v1.0 快捷键与功能速查表

> **单二进制、32 种语言静态内置、零外部 `runtime/` 依赖、Catppuccin Mocha 默认主题、相对行号、彩虹括号、自动括号配对、低延迟实时补全**

## 1. 插入模式、补全与剪贴板行为
| 快捷键 | 功能 |
| :--- | :--- |
| `jk` / `jj` / `Esc` | 退出插入模式回到 Normal 模式（光标左移 1 格；Insert 模式无任何选区背景高亮；默认开启括号/引号自动成对补全 `auto_pairs`） |
| `Ctrl-n` / `Ctrl-p`（或 `↓` / `↑`） | 补全菜单上下选择候选词（禁止 `Tab` / `S-Tab` 误切补全项；默认 50ms 极速触发、单字符即弹） |
| `Ctrl-y` | **确认当前补全项**（唯一确认键；按 `Enter` 会关闭补全并正常换行，绝不误选） |
| `Ctrl-x` | 手动触发补全菜单 |
| `Ctrl-s` | 保存当前文件（Normal / Insert 模式均可用，默认保存自动格式化） |
| `u` / `Ctrl-r` | 撤销 / 重做 |
| `p` / `P` | 粘贴系统剪贴板 `+` 到光标后 / 前（**光标停在粘贴内容末尾**；Visual `p` 替换选区**不覆盖**剪贴板） |
| `.`（支持前缀数字如 `3.`） | 点重复上一次编辑（支持 `dd`、`dw`、`ciw`+输入、`>>`、`<<`、`gcc`、`x`、`X`、`r`、`~`、`J` 等） |

> **剪贴板严格隔离**：仅显式复制（`y`、`yy`、`Y`、Visual `y`）写入系统剪贴板 `+`；所有删除与修改（`d`、`dd`、`x`、`X`、`c`、`cc`、`C`、`s`、`S`、Visual `d`/`c`/`p`）均使用内部寄存器，绝不污染系统剪贴板。

## 2. Vim 操作符、Visual 模式与正则替换
| 快捷键 / 命令 | 功能 |
| :--- | :--- |
| `d` / `c` / `y` + 动作或文本对象 | 删除 / 修改 / 复制（如 `dw`、`cw`、`d$`、`di"`、`ci(`、`yiw`、`daf`、`d2w`） |
| `dd` / `cc` / `yy` | 删除 / 修改 / 复制整行（支持计数，如 `3dd`、`2yy`） |
| `C` / `Y` | 修改到行尾 / 复制到行尾（删除到行尾请用 `d$`） |
| `D`（`Shift-d`） | **弹出当前行完整诊断信息浮窗**（含级别、来源与完整多行消息；`Esc` 或移动光标自动关闭） |
| `x` / `X` / `s` / `S` | 删当前字符 / 删前字符 / 替换当前字符 / 修改整行 |
| `r<ch>` / `~` / `J` | 替换单个字符 / 切换大小写 / 合并下一行 |
| `>` / `<` / `=` + 动作或双敲 | 缩进 / 反缩进 / 格式化（`>>`、`<<`、`==`） |
| `gc` + 动作 / `gcc` | 切换代码注释（单行或范围） |
| `v` | **字符级 Visual 选择** |
| `V` | **整行级 Visual-Line 选择**（上下移动始终完整锁定整行） |
| `Ctrl-v` | **矩形列块 Visual-Block 选择**（支持 `I` 左边界多行插入、`A` 右边界多行追加、`c` 列修改、`d` 列删除、`y` 列复制） |
| `ms<ch>` / `mr<old><new>` / `md<ch>` | 添加 / 替换 / 删除环绕括号或引号（Surround） |
| `:s/pat/rep/g` | 当前行正则替换（Visual 模式下按 `:` 自动预填 `'<,'>`，仅在**选区/列块范围**内替换！） |
| `:%s/pat/rep/g` | 全文正则替换（支持 `i` 忽略大小写、`\1`/`&` 捕获组引用、`:s#a#b#g` 自定义分隔符） |

## 3. 搜索、跳转与统一空间窗口导航
| 快捷键 / 命令 | 功能 |
| :--- | :--- |
| `/` / `?` / `*` | 向下正则搜索 / 向上正则搜索 / 搜索光标下单词（按 `Esc` **保留**搜索高亮） |
| `n` / `N` | **始终向下** / **始终向上**跳转匹配项，并**自动居中屏幕（`zz`）** |
| `:noh`（或 `:nohlsearch`） | 手动清除搜索匹配高亮 |
| `0` / `^` / `$` / `%` / `gg` / `G` | 行首 / 首个非空字符 / 行尾 / 括号匹配 / 文件头 / 文件尾（`12G` 跳第 12 行） |
| `K` | LSP 悬停文档（Hover） |
| `gd` / `gD` / `gr` / `gi` / `gy` | 跳转定义 / 声明 / 引用 / 实现 / 类型定义 |
| `[d` / `]d`、`[f` / `]f`、`[g` / `]g` | 上/下一个诊断、函数、Git 修改块 |
| `Shift-H` / `Shift-L`（或 `[b`/`]b`） | 切换上一个 / 下一个 Buffer |
| `Ctrl-h` / `Ctrl-j` / `Ctrl-k` / `Ctrl-l` | **统一空间窗口导航**：在编辑分屏间移动；最左分屏按 `Ctrl-h` 直达**左侧文件树**；最底分屏按 `Ctrl-j` 直达**底部终端**（当前聚焦面板边框高亮） |
| `Ctrl-w v` / `Ctrl-w s` / `Ctrl-w q` / `Ctrl-w o` | 垂直分屏 / 水平分屏 / 关闭分屏 / 仅保留当前分屏 |

## 4. LazyVim `<Space>` Leader 快捷键
| 快捷键 | 功能 |
| :--- | :--- |
| `<Space><Space>` 或 `<Space>ff` | 模糊找文件（**CWD 当前工作目录**） |
| `<Space>fF` | 模糊找文件（**项目根 / Workspace Root**） |
| `<Space>fb` 或 `<Space>bb` | 搜索已打开的 Buffer |
| `<Space>fr` | 跳转历史列表 |
| `<Space>fe` | 当前 Buffer 目录文件浏览器 |
| `<Space>/` 或 `<Space>sg` | 全局 Grep 文本搜索（**CWD 当前工作目录**） |
| `<Space>sG` | 全局 Grep 文本搜索（**项目根 / Workspace Root**） |
| `<Space>ss` / `<Space>sS` | 搜索当前文档符号 / 工作区符号 |
| `<Space>sd` / `<Space>sD` | 当前文档诊断列表 / 工作区诊断列表（`<Space>cd` / `<Space>cD` 同样保留） |
| `<Space>e` / `<Space>E` | **纯开关**左侧文件树侧边栏（可见则隐藏，隐藏则打开并聚焦）/ 聚焦文件树 |
| `<Space>tt` 或 `Ctrl-\` | 开关居中**浮窗终端**（隐藏时后台保活） |
| `<Space>th` | 开关**底部拆分终端**（隐藏时后台保活） |
| `<Space>bd` / `<Space>bD` / `<Space>bo` | 关闭当前 Buffer（**不破坏分屏**）/ 强制关闭 / 关闭其他未修改 Buffer |
| `<Space>ca` / `<Space>cr` / `<Space>cf` | Code Action / 重命名符号 / 格式化当前文档 |
| `<Space>cd` / `<Space>cD` | 当前文档诊断列表 / 工作区诊断列表 |
| `<Space>uh` | **一键开关 LSP Inlay Hints** |
| `<Space>gg` | Git 修改文件列表 |
| `<Space>qs` / `<Space>ql` / `<Space>qw` | 恢复当前项目会话 / 恢复上次会话 / 手动保存会话（**完整保存并恢复多窗口分屏布局**） |
| `<Space>?` | 命令面板 |

### Picker 弹窗内快捷键（Find Files / Global Grep 等）
> File Picker 与 Global Grep 顶部边框实时显示当前模式与根目录（如 `Files (CWD): ~/Projects/helix-hx`、`Grep (Root): ~/Projects/helix-hx [+hidden]`）。

| 快捷键 | 功能 |
| :--- | :--- |
| `Alt-h` | **实时热切换隐藏文件**（保留搜索词，包含 `.env`/`.github/` 等，始终排除 `.git/`；仅本次 Picker 生效） |
| `Alt-i` | **实时热切换忽略文件**（保留搜索词，无视 `.gitignore` 等规则，始终排除 `.git/`；仅本次 Picker 生效） |
| `Ctrl-t` | 开关右侧预览面板 |
| `Ctrl-n` / `Ctrl-p`（或 `↓` / `↑` / `Tab`） | 上下选择候选项（`Ctrl-d` / `Ctrl-u` 翻页） |
| `Enter` / `Ctrl-v` / `Ctrl-s` | 当前窗口打开 / 垂直分屏打开 / 水平分屏打开 |
| `Esc` / `Ctrl-c` | 关闭 Picker |

## 5. 左侧文件树侧边栏（Nerd Font + Git 状态，聚焦时）
| 快捷键 | 功能 |
| :--- | :--- |
| `j` / `k` / `g` / `G` | 上下移动 / 顶部 / 底部 |
| `Enter` / `l` | 展开或折叠目录 / 打开文件（文件树保持打开，焦点回到编辑区） |
| `h` | 折叠目录或跳到父目录 |
| `v` / `s` | 垂直分屏 / 水平分屏打开文件 |
| `a` / `r` / `d` | 新建文件或目录（`/` 结尾建目录）/ 重命名 / 删除 |
| `H` / `R` | 切换显示 `.` 开头隐藏文件 / 刷新文件树与 Git 状态（`M`/`?`/`A`/`D`/`R`） |
| `+` / `-` | 调宽 / 调窄侧边栏 |
| `Ctrl-l` | 保持文件树打开，焦点切回编辑区 |
| `q` / `Esc` | 关闭文件树 |

## 6. 内置 PTY 终端快捷键（聚焦时）
| 快捷键 | 功能 |
| :--- | :--- |
| `Ctrl-\` | 隐藏终端（Shell 进程继续在后台保活） |
| `Alt-e` | 焦点切回编辑区（底部终端保持可见） |

## 7. 独立配置目录与简洁 LSP 覆盖
`hx` 读取独立配置目录 `~/.config/helix-hx/config.toml`（与上游 `~/.config/helix` 完全隔离，无配置文件时零报错使用内置默认）。

可在 `~/.config/helix-hx/config.toml` 中直接指定任意语言的 LSP 可执行文件路径与参数：
```toml
theme = "catppuccin_mocha" # 内置 catppuccin_mocha (默认) / catppuccin_frappe / tokyonight

[lsp_overrides.python]
command = "/usr/local/bin/basedpyright-langserver"
args = ["--stdio"]

[lsp_overrides.typescript]
command = "/home/user/.local/bin/vtsls"
args = ["--stdio"]
```
