# gp

基于 OpenTUI Rust binding（`opentui` crate）的本地 Git 多项目启动器；`src/main.rs` 中的 `build(&App)` 是 `main()` 与 `TestApp` 测试共用的 UI 入口。

## 构建与运行

- `opentui = "=0.9.17"` 必须与 `scripts/fetch-opentui.sh` 的 `VERSION` 一致；`.cargo/config.toml` 设 `OPENTUI_LIB_DIR=vendor/opentui-native`（gitignored），换环境先跑 `sh scripts/fetch-opentui.sh`。
- 配置必须显式存在于 `~/.config/gp/config.toml`（或 `$XDG_CONFIG_HOME/gp/config.toml`），无默认 roots；扫描根目录和 `open`/`hunk`/`lazygit` 命令都来自该文件。
- 验证：`cargo fmt --check`、`cargo test --locked`、`cargo clippy --all-targets --all-features --locked -- -D warnings`；发布构建 `cargo build --release --locked`。
- 二进制名为 `gp`（`cargo install --path .` 安装到 `~/.cargo/bin/gp`）；需要其他命令名时自行建软链接，不要另复制二进制。
- 清理中间产物时保留 `target/release` 依赖缓存以维持快速增量构建；`vendor/opentui-native` 为链接所需，勿删。

## 列表口径（已定）

- 排序：`changes` 数量倒序（未返回视作 0）→ 最后 commit 时间倒序 → 路径；同一仓库的 worktree 按 `.git` 的 common git dir（`Project::repo_key`）聚合成组、相邻展示，组间按组内最高 `changes` / 最新 commit / 仓库路径排序；`State::visible()` 不按启动 MRU 排序，启动外部工具只保留 `selected` 与 `query`。
- 时间：`git_status::fetch` 用一条 `git log -1 --format=%ct%x09%cd --date=format:%m-%d %H:%M` 同时取排序 epoch 与本地时区 `MM-DD HH:MM`（当前无时间格式化依赖）。
- 路径与分支分别按 `char_width` CJK 宽度软换行：路径占 1..N 行（整宽，首行 `> `），分支占 1..M 行（空分支也占一行），时间/状态右对齐在最后一行；列表路径为 `$HOME` 之后（`src/display.rs::home_relative`），footer 仍显示绝对路径。
- 同仓 worktree 用 2 列树标记分层：组首 `▸ `（accent），后续成员路径行 `  ├ ` / `  └ `、分支行 `  │ ` / `    `，竖线与组首文字左缘对齐；成员的路径/分支换行宽度统一走 `src/display.rs::row_text_width`（渲染与 `State::ensure_visible` 共用），选中态由选中背景与前景覆盖表达。
- 搜索需 `s` 显式激活（`search_active`）：激活时所有字符（含 `j/k`）进输入框，`Esc` 收起并保留 query；未激活时只有 `s/q/j/k/d/l/r/?/↑↓/Enter/Esc` 是快捷键，普通字母不输入；仅 `q` 退出，`Esc` 只用于收起搜索/关闭弹层，在列表态不退出。`r` 后台重扫 roots 并逐项重拉状态/时间。`?` 打开快捷键帮助层，`Esc`/`?` 关闭；底部状态栏默认只显示选中项目路径，不放快捷键提示。
- 异步 `StatusUpdate` 返回后会动态重排，选中态按 `path` 保持，滚动按渲染行计算（`State::ensure_visible`）；鼠标滚轮每步滚动 3 个渲染行（`State::scroll_rows`），并同步选中新视口首个项目，使 `selected` 始终可见、到头/尾后按键与滚轮都能继续。

## 约定

- 视觉与代码规范对齐 `../rust-tui-template`（10 个语义色槽见 `src/tokens.rs`）：
  - 颜色只通过 `Tokens` 引用，禁止在渲染点硬编码色值；`accent` 只承担品牌/动作强调，不承担选中职责；状态色只表达状态。
  - 选中行所有前景（标记、主文、分支、时间、状态）统一由 `Tokens::fg_for` 覆盖为 `text.selection`，背景为 `background.selection`。
  - 三段式全屏：根 `View` 列向 + 标题 / 主体 `grow` / 页脚三个 `Text`，无边框、无 padding、无 gap；错误时页脚整行替换为语义错误色 + 错误底色的单行横幅，优先级高于其他提示。
  - 显示宽度与软换行统一走 `src/display.rs` 的 `char_width` / `display_width` / `wrap_chars` 等工具，不按字节或 `chars().count()` 计算；列表按渲染行滚动并保持选中项可见。
  - 搜索键位契约：`s` 唯一搜索激活入口（`/` 无效），激活时所有字符进输入框，`Esc` 收起并保留 query；未激活时只有列表键位是快捷键，普通字母忽略。
- UI API 以 `.agents/skills/opentui/docs/**/*.mdx` 为准；widget 句柄可低成本 clone。
- Rust 代码用 `Result`、不在测试外 `unwrap`、测试名描述行为；细则见 `.agents/skills/rust-best-practices/references/chapter_*.md`。
- 先一次性确认会改变结果的口径（排序/时间/展示格式）再动手；最小改动、复用 `src/display.rs` 的公共宽度与换行工具，不引入新依赖。
