# gp · Git Project Palette

本地 Git 多项目启动器：`gp` 唤起全屏项目列表，`Enter` / `d` / `l` 把整个终端交给外部工具，退出后回到列表并保留搜索词与选中位置。

## Setup

```sh
sh scripts/fetch-opentui.sh   # downloads the native library matching Cargo.toml
cargo install --path .        # installs gp into ~/.cargo/bin
mkdir -p ~/.config/gp
cp config.example.toml ~/.config/gp/config.toml
```

编辑 `~/.config/gp/config.toml`（或 `$XDG_CONFIG_HOME/gp/config.toml`）配置 `roots`。配置文件必须显式存在；扫描根目录、命令均在此静态配置。

## Keys

- `↑` / `↓`（或 `j` / `k`）移动选中
- `s` 激活搜索输入框，实时过滤（项目名 / 路径 / 分支，子序列模糊匹配）；激活时所有字符与 `Backspace` 都作用于输入框，`Esc` 收起输入框并保留过滤词；未激活时字母键不输入
- 未激活时：`Enter` 打开打开方式菜单（`1` 终端 / `2` openidea / `3` diffcode / `4` zed，`↑↓` 移动，`Enter` 确认，`Esc` 取消）、`d` 唤起 `hunk diff`、`l` 唤起 `lazygit`、`r` 重扫目录并刷新 git 状态、`?` 查看快捷键、`q` 退出（`Esc` 只关闭输入框/弹层，不退出）

## Status

`✓` 干净、`● N` 变更总数（已修改 + 已暂存 + 未跟踪）、`↑ N` / `↓ N` upstream 领先/落后、`?` git status 失败。启动时并发拉取，返回即逐行更新。

列表按「有变更优先 → 最后 commit 时间倒序」排列，显示 Home 之后的完整项目路径与分支名（过长均自动换行）及最后 commit 时间（`MM-DD HH:MM`）。

## Development

```sh
cargo test --locked
cargo clippy --all-targets --all-features --locked -- -D warnings
```
