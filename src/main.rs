mod config;
mod display;
mod git_status;
mod logic;
mod scan;
mod tokens;

use std::{
    cell::{Cell, RefCell},
    path::PathBuf,
    process::{Command, Stdio},
    rc::Rc,
    sync::Arc,
};

use opentui::input::MouseEventKind;
use opentui::prelude::*;
use opentui::style::{Span, Stylize};

use crate::config::{Commands, Config};
use crate::display::{
    STATUS_WIDTH, branch_marker, branch_text_width, display_path, display_width, ellipsis_left,
    group_marker, group_span, layout_widths, pad_left, pad_right, row_text_width, truncate_right,
    wrap_chars,
};
use crate::git_status::{GitStatus, Project, status_parts};
use crate::logic::{Action, Intent, Phase, State, Tool};
use crate::tokens::{Tokens, span};

const TOKENS: Tokens = Tokens::DARK;

const SEARCH_PROMPT: &str = "s 搜索名称 / 路径 / 分支  ·  r 刷新";
const HELP_ROWS: [(&str, &str); 8] = [
    ("↑↓ / j k", "移动选中"),
    ("s", "搜索名称 / 路径 / 分支"),
    (
        "Enter",
        "打开方式：1 终端 · 2 openidea · 3 diffcode · 4 zed",
    ),
    ("d", "hunk diff"),
    ("l", "lazygit"),
    ("r", "重扫目录并刷新 git 状态"),
    ("?", "快捷键"),
    ("q", "退出"),
];

#[derive(Clone)]
struct Ui {
    header: Text,
    list: Text,
    footer: Text,
    size: Rc<Cell<(u32, u32)>>,
}

struct StatusUpdate {
    path: String,
    git: Option<GitStatus>,
}

struct ScanUpdate {
    projects: Vec<Project>,
}

fn spawn_status_fetch(proxy: AppProxy, path: String) {
    std::thread::spawn(move || {
        let git = git_status::fetch(&path);
        let _ = proxy.send(StatusUpdate { path, git });
    });
}

fn render(ui: &Ui, state: &State) {
    let (width, height) = ui.size.get();
    let width = (width as usize).max(20);
    let rows = (height as usize).saturating_sub(2);

    let (prompt, prompt_fg, prompt_w) = if state.search_active {
        (
            format!("{}▌", state.query),
            TOKENS.text.base,
            display_width(&state.query) + 1,
        )
    } else if state.query.is_empty() {
        (
            SEARCH_PROMPT.to_owned(),
            TOKENS.text.muted,
            display_width(SEARCH_PROMPT),
        )
    } else {
        (
            state.query.clone(),
            TOKENS.text.muted,
            display_width(&state.query),
        )
    };
    let mut header = vec![
        span("gp", TOKENS.text.action.primary.base, None).bold(),
        span("  ", TOKENS.text.base, None),
        span(prompt, prompt_fg, None),
    ];
    header.push(span(
        " ".repeat(width.saturating_sub(4 + prompt_w)),
        TOKENS.text.base,
        None,
    ));
    ui.header.set_text(header);

    let items = state.visible();
    let mut lines: Vec<Span<'static>> = Vec::new();
    if state.help {
        for (key, desc) in HELP_ROWS {
            lines.push(span(format!("  {key:<12}"), TOKENS.text.muted, None));
            lines.push(span(desc, TOKENS.text.base, None));
            lines.push("\n".into());
        }
    } else if let Some(picker) = state.picker {
        for (i, tool) in Tool::PICKER.iter().enumerate() {
            let selected = i == picker;
            let bg = TOKENS.selection_bg(selected);
            let fg = TOKENS.fg_for(TOKENS.text.base, selected);
            let row = format!(" {}. {}", i + 1, tool.label());
            lines.push(span(pad_right(&row, width), fg, bg));
            lines.push("\n".into());
        }
    } else if items.is_empty() {
        let message = if state.projects.is_empty() {
            "  无扫描仓库：请检查配置中的 roots"
        } else {
            "  无匹配项目"
        };
        lines.push(span(pad_right(message, width), TOKENS.text.muted, None));
        lines.push("\n".into());
    } else {
        let widths = layout_widths(width);
        let mut rendered_rows = 0usize;
        let mut remaining_rows = rows;
        let keys: Vec<String> = items.iter().map(|p| p.repo_key.clone()).collect();
        for (idx, project) in items.iter().enumerate() {
            let (group_start, group_end) = group_span(&keys, idx);
            let group_size = group_end - group_start;
            let index_in_group = idx - group_start;
            let path_chunks = wrap_chars(
                display_path(&project.path),
                row_text_width(widths.path, &keys, idx),
            );
            let branch = project.git.as_ref().map_or("", |g| g.branch.as_str());
            let branch_chunks = wrap_chars(branch, branch_text_width(widths.branch, &keys, idx));
            let item_rows = path_chunks.len() + branch_chunks.len();
            if rendered_rows + item_rows <= state.scroll {
                rendered_rows += item_rows;
                continue;
            }
            if rendered_rows >= state.scroll + rows {
                break;
            }
            let selected = project.path == state.selected;
            let bg = TOKENS.selection_bg(selected);
            let fg = TOKENS.fg_for(TOKENS.text.base, selected);
            let muted = TOKENS.fg_for(TOKENS.text.muted, selected);
            let (base, remote) = status_parts(&project.git);
            let base_fg = TOKENS.fg_for(
                if project.git.as_ref().is_some_and(|g| !g.ok) {
                    TOKENS.feedback.error
                } else if project.git.as_ref().is_some_and(|g| g.changes > 0) {
                    TOKENS.feedback.warning
                } else {
                    TOKENS.feedback.success
                },
                selected,
            );
            let remote_fg = TOKENS.fg_for(TOKENS.text.action.primary.base, selected);

            for (i, chunk) in path_chunks.iter().enumerate() {
                let row = rendered_rows + i;
                if row < state.scroll || row >= state.scroll + rows {
                    continue;
                }
                let (marker, marker_accent) = group_marker(selected, group_size, index_in_group);
                let marker_fg = if marker_accent && !selected {
                    TOKENS.text.action.primary.base
                } else {
                    muted
                };
                lines.push(span(if i == 0 { marker } else { "    " }, marker_fg, bg));
                lines.push(span(
                    pad_right(chunk, row_text_width(widths.path, &keys, idx)),
                    fg,
                    bg,
                ));
                lines.push("\n".into());
                remaining_rows = remaining_rows.saturating_sub(1);
            }
            for (i, chunk) in branch_chunks.iter().enumerate() {
                let row = rendered_rows + path_chunks.len() + i;
                if row < state.scroll || row >= state.scroll + rows {
                    continue;
                }
                lines.push(span(branch_marker(group_size, index_in_group), muted, bg));
                lines.push(span(
                    pad_right(chunk, branch_text_width(widths.branch, &keys, idx)),
                    muted,
                    bg,
                ));
                if i + 1 == branch_chunks.len() {
                    if widths.time > 0 {
                        let time = project
                            .git
                            .as_ref()
                            .map_or("", |g| g.modified_text.as_str());
                        lines.push(span(" ", muted, bg));
                        lines.push(span(pad_left(time, widths.time), muted, bg));
                    }
                    lines.push(span(
                        " ".repeat(
                            STATUS_WIDTH
                                .saturating_sub(display_width(&base) + display_width(&remote)),
                        ),
                        muted,
                        bg,
                    ));
                    lines.push(span(base.clone(), base_fg, bg));
                    if !remote.is_empty() {
                        lines.push(span(remote.clone(), remote_fg, bg));
                    }
                } else {
                    lines.push(span(" ".repeat(widths.meta), muted, bg));
                }
                lines.push("\n".into());
                remaining_rows = remaining_rows.saturating_sub(1);
            }
            rendered_rows += item_rows;
        }
        if remaining_rows > 0 {
            lines.push(span(" ".repeat(width), TOKENS.text.base, None));
            lines.push("\n".into());
        }
    }
    ui.list.set_text(lines);

    let footer: Vec<Span<'static>> = if !state.error.is_empty() {
        vec![span(
            pad_right(
                &truncate_right(&format!("错误：{}", state.error), width),
                width,
            ),
            TOKENS.feedback.error,
            Some(TOKENS.background.feedback.error),
        )]
    } else {
        let path = state
            .selected_project()
            .map_or(String::new(), |p| ellipsis_left(&p.path, width));
        vec![span(pad_right(&path, width), TOKENS.text.muted, None)]
    };
    ui.footer.set_text(footer);
}

fn launch_external(
    app: &App,
    state: &Rc<RefCell<State>>,
    ui: &Ui,
    commands: &Commands,
    tool: Tool,
) {
    let command = match tool {
        Tool::Open => &commands.open,
        Tool::OpenIdea => &commands.openidea,
        Tool::DiffCode => &commands.diffcode,
        Tool::Zed => &commands.zed,
        Tool::Hunk => &commands.hunk,
        Tool::LazyGit => &commands.lazygit,
    };
    if !config::program_available(command) {
        state.borrow_mut().reduce(Action::Fail(format!(
            "{} 未安装或启动失败：请检查配置中的命令",
            config::command_program(command)
        )));
        render(ui, &state.borrow());
        return;
    }
    let Some(path) = state.borrow().selected_project().map(|p| p.path.clone()) else {
        state
            .borrow_mut()
            .reduce(Action::Fail("无选中项目，未启动".into()));
        render(ui, &state.borrow());
        return;
    };
    let expanded = config::expand(command).replace("{path}", &config::shell_quote(&path));
    let tool_name = tool.name();
    state.borrow_mut().reduce(Action::Launch(tool));
    if state.borrow().phase != Phase::External {
        render(ui, &state.borrow());
        return;
    }

    if tool.detached() {
        use std::os::unix::process::CommandExt;
        let mut env: std::collections::HashMap<String, String> = std::env::vars().collect();
        env.insert("TERM".into(), "xterm-256color".into());
        let result = Command::new("sh")
            .arg("-c")
            .arg(&expanded)
            .current_dir(&path)
            .env_clear()
            .envs(env)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .process_group(0)
            .spawn();
        spawn_status_fetch(app.proxy(), path);
        let mut current = state.borrow_mut();
        current.reduce(Action::Resume);
        if let Err(e) = result {
            current.reduce(Action::Fail(format!("{tool_name} 启动失败：{e}")));
        }
        render(ui, &current);
        return;
    }

    let ui_task = ui.clone();
    let state_task = Rc::clone(state);
    app.release_terminal(move |cx| {
        // Herdr sets TERM=dumb, so restore a usable TERM for external tools.
        let mut env: std::collections::HashMap<String, String> = std::env::vars().collect();
        env.insert("TERM".into(), "xterm-256color".into());
        if tool == Tool::Hunk {
            // Ghostty makes hunkdiff's @opentui/core return unicode-wide (3), which its JS enum rejects.
            env.insert("OPENTUI_FORCE_UNICODE".into(), "1".into());
        }
        let result = Command::new("sh")
            .arg("-c")
            .arg(&expanded)
            .current_dir(&path)
            .env_clear()
            .envs(env)
            .status();
        spawn_status_fetch(cx.app().proxy(), path.clone());
        cx.defer(move |_cx| {
            let mut current = state_task.borrow_mut();
            current.reduce(Action::Resume);
            if let Err(e) = result {
                current.reduce(Action::Fail(format!("{tool_name} 启动失败：{e}")));
            }
            render(&ui_task, &current);
        });
    });
}

fn build_with(
    app: &App,
    initial: State,
    commands: Commands,
    roots: Arc<Vec<PathBuf>>,
) -> Rc<RefCell<State>> {
    let state = Rc::new(RefCell::new(initial));
    let commands = Rc::new(commands);
    app.root().bg(TOKENS.background.base).column();
    let header = Text::new(app, "")
        .bg(TOKENS.background.base)
        .wrap(WrapMode::None);
    let list = Text::new(app, "")
        .bg(TOKENS.background.base)
        .wrap(WrapMode::None)
        .grow(1.0);
    let footer = Text::new(app, "")
        .bg(TOKENS.background.base)
        .wrap(WrapMode::None);
    app.root().add(&header).add(&list).add(&footer);

    let ui = Ui {
        header,
        list,
        footer,
        size: Rc::new(Cell::new((80, 24))),
    };
    render(&ui, &state.borrow());

    let ui_layout = ui.clone();
    let state_layout = Rc::clone(&state);
    app.on_layout_changed(move |_cx, width, height| {
        ui_layout.size.set((width, height));
        let mut state = state_layout.borrow_mut();
        state.visible_rows = (height as usize).saturating_sub(2);
        state.widths = layout_widths((width as usize).max(20));
        state.ensure_visible();
        render(&ui_layout, &state);
    });

    let ui_msg = ui.clone();
    let state_msg = Rc::clone(&state);
    app.on_message(move |_cx, update: &StatusUpdate| {
        state_msg
            .borrow_mut()
            .reduce(Action::Status(update.path.clone(), update.git.clone()));
        render(&ui_msg, &state_msg.borrow());
    });

    let ui_scan = ui.clone();
    let state_scan = Rc::clone(&state);
    app.on_message(move |cx, update: &ScanUpdate| {
        state_scan
            .borrow_mut()
            .reduce(Action::Refresh(update.projects.clone()));
        let paths: Vec<String> = state_scan
            .borrow()
            .projects
            .iter()
            .map(|p| p.path.clone())
            .collect();
        for path in paths {
            spawn_status_fetch(cx.app().proxy(), path);
        }
        render(&ui_scan, &state_scan.borrow());
    });

    let ui_mouse = ui.clone();
    let state_mouse = Rc::clone(&state);
    app.on_mouse(move |_cx, event| {
        let delta = match event.kind {
            MouseEventKind::ScrollUp => -3,
            MouseEventKind::ScrollDown => 3,
            _ => return,
        };
        state_mouse.borrow_mut().scroll_rows(delta);
        render(&ui_mouse, &state_mouse.borrow());
    });

    let state_key = Rc::clone(&state);
    app.on_key(move |cx, key| {
        let intent = state_key.borrow().on_key(key);
        match intent {
            Intent::Quit => cx.quit(),
            Intent::Move(delta) => {
                state_key.borrow_mut().reduce(Action::Move(delta));
                render(&ui, &state_key.borrow());
            }
            Intent::Type(c) => {
                state_key.borrow_mut().reduce(Action::Type(c));
                render(&ui, &state_key.borrow());
            }
            Intent::Backspace => {
                state_key.borrow_mut().reduce(Action::Backspace);
                render(&ui, &state_key.borrow());
            }
            Intent::ActivateSearch => {
                state_key.borrow_mut().reduce(Action::ActivateSearch);
                render(&ui, &state_key.borrow());
            }
            Intent::DeactivateSearch => {
                state_key.borrow_mut().reduce(Action::DeactivateSearch);
                render(&ui, &state_key.borrow());
            }
            Intent::Refresh => {
                let proxy = cx.app().proxy();
                let roots = Arc::clone(&roots);
                std::thread::spawn(move || {
                    let projects = scan::scan(&roots);
                    let _ = proxy.send(ScanUpdate { projects });
                });
            }
            Intent::OpenPicker => {
                state_key.borrow_mut().reduce(Action::OpenPicker);
                render(&ui, &state_key.borrow());
            }
            Intent::ClosePicker => {
                state_key.borrow_mut().reduce(Action::ClosePicker);
                render(&ui, &state_key.borrow());
            }
            Intent::PickerMove(delta) => {
                state_key.borrow_mut().reduce(Action::PickerMove(delta));
                render(&ui, &state_key.borrow());
            }
            Intent::ToggleHelp => {
                state_key.borrow_mut().reduce(Action::ToggleHelp);
                render(&ui, &state_key.borrow());
            }
            Intent::CloseHelp => {
                state_key.borrow_mut().reduce(Action::CloseHelp);
                render(&ui, &state_key.borrow());
            }
            Intent::Launch(tool) => {
                launch_external(cx.app(), &state_key, &ui, &commands, tool);
            }
            Intent::None => {
                if !state_key.borrow().error.is_empty() {
                    state_key.borrow_mut().reduce(Action::Fail(String::new()));
                    render(&ui, &state_key.borrow());
                }
            }
        }
    });

    state
}

/// Shared UI entry for `main()` and `TestApp` tests.
fn build(app: &App) -> Result<Rc<RefCell<State>>, String> {
    let Config { roots, commands } = config::load()?;
    let projects = scan::scan(&roots);
    Ok(build_with(
        app,
        State::new(projects),
        commands,
        Arc::new(roots),
    ))
}

fn main() -> opentui::Result<()> {
    let app = App::new(AppOptions::default().with_theme(Theme::dark()))?;
    let state = build(&app).map_err(opentui::Error::other)?;
    let paths: Vec<String> = state
        .borrow()
        .projects
        .iter()
        .map(|p| p.path.clone())
        .collect();
    for path in paths {
        spawn_status_fetch(app.proxy(), path);
    }
    app.run()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git_status::Project;
    use opentui::testing::TestApp;

    fn fixtures() -> Vec<Project> {
        ["git-tui", "我的笔记"]
            .into_iter()
            .map(|name| Project {
                path: format!("/repos/{name}"),
                name: name.into(),
                repo_key: format!("/repos/{name}"),
                git: Some(GitStatus {
                    branch: "main".into(),
                    changes: 0,
                    ahead: 0,
                    behind: 0,
                    upstream: true,
                    modified: 1700000000,
                    modified_text: "11-14 22:13".into(),
                    ok: true,
                }),
            })
            .collect()
    }

    fn commands() -> Commands {
        Commands {
            open: "$SHELL".into(),
            openidea: "openidea".into(),
            diffcode: "diffcode".into(),
            zed: "zed".into(),
            hunk: "hunk".into(),
            lazygit: "lazygit".into(),
        }
    }

    fn no_roots() -> Arc<Vec<PathBuf>> {
        Arc::new(Vec::new())
    }

    fn screen(app: &TestApp, height: u32) -> String {
        let frame = app.render();
        (0..height)
            .map(|row| frame.row(row).trim_end().to_owned())
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn build_should_render_projects_status_and_hint() {
        let app = TestApp::new(100, 6);
        build_with(&app, State::new(fixtures()), commands(), no_roots());
        let text = screen(&app, 6);
        assert!(
            text.contains("git-tui"),
            "expected project name, got:\n{text}"
        );
        assert!(text.contains("✓"), "expected clean status, got:\n{text}");
        assert!(
            !text.contains("↑↓/jk move"),
            "footer should not show shortcut hints:\n{text}"
        );
        assert!(
            text.contains("/repos/git-tui"),
            "expected footer to show selected path:\n{text}"
        );
    }

    #[test]
    fn question_mark_shows_shortcuts_and_escape_returns_to_list() {
        let app = TestApp::new(100, 14);
        let state = build_with(&app, State::new(fixtures()), commands(), no_roots());
        app.press("?");
        assert!(state.borrow().help);
        let text = screen(&app, 14);
        assert!(text.contains("移动选中"), "expected help overlay:\n{text}");
        assert!(text.contains("lazygit"), "expected help overlay:\n{text}");
        app.press("Escape");
        assert!(!state.borrow().help);
        assert!(screen(&app, 14).contains("git-tui"));
    }

    #[test]
    fn enter_shows_open_picker_and_escape_returns_to_list() {
        let app = TestApp::new(100, 8);
        let state = build_with(&app, State::new(fixtures()), commands(), no_roots());
        app.press("Enter");
        let text = screen(&app, 8);
        assert!(text.contains("1. 终端"), "expected picker menu:\n{text}");
        assert!(text.contains("4. zed"), "expected picker menu:\n{text}");
        assert_eq!(state.borrow().picker, Some(0));
        app.press("j");
        assert_eq!(state.borrow().picker, Some(1));
        app.press("Escape");
        assert_eq!(state.borrow().picker, None);
        let text = screen(&app, 8);
        assert!(text.contains("git-tui"), "expected list back:\n{text}");
    }

    #[test]
    fn type_and_backspace_should_filter_projects() {
        let app = TestApp::new(100, 6);
        let state = build_with(&app, State::new(fixtures()), commands(), no_roots());
        app.press("g");
        assert_eq!(
            state.borrow().query,
            "",
            "inactive input should ignore letters"
        );
        app.press("s");
        app.press("g");
        app.press("t");
        let text = screen(&app, 6);
        assert!(
            text.contains("git-tui"),
            "expected fuzzy match, got:\n{text}"
        );
        assert!(
            !text.contains("我的笔记"),
            "expected non-match hidden, got:\n{text}"
        );
        assert_eq!(state.borrow().query, "gt");
        app.press("Backspace");
        app.press("Backspace");
        assert_eq!(state.borrow().query, "");
        assert!(screen(&app, 6).contains("我的笔记"));
    }

    #[test]
    fn header_shows_cursor_only_when_search_is_active() {
        let app = TestApp::new(100, 6);
        build_with(&app, State::new(fixtures()), commands(), no_roots());
        assert!(screen(&app, 6).contains(SEARCH_PROMPT));
        app.press("s");
        assert!(screen(&app, 6).contains("▌"));
        app.press("g");
        app.press("Escape");
        let text = screen(&app, 6);
        assert!(!text.contains("▌"), "cursor should hide on Esc:\n{text}");
        assert!(text.contains("g"), "filter should be kept on Esc:\n{text}");
    }

    #[test]
    fn empty_query_function_keys_and_error_clearing_should_work() {
        let app = TestApp::new(100, 6);
        let state = build_with(&app, State::new(fixtures()), commands(), no_roots());
        state
            .borrow_mut()
            .reduce(Action::Fail("hunk 未安装".into()));
        app.press(" ");
        assert!(state.borrow().error.is_empty());
        assert_eq!(state.borrow().query, "");
        assert_eq!(state.borrow().phase, Phase::List);
    }

    #[test]
    fn cjk_width_helpers_should_truncate_and_ellipsize() {
        assert_eq!(display_width("我的笔记"), 8);
        assert_eq!(truncate_right("我的笔记repo", 7), "我的笔…");
        assert_eq!(
            ellipsis_left("/srv/repos/notes/我的笔记", 12),
            "…es/我的笔记"
        );
    }

    #[test]
    fn render_shows_home_relative_wrapped_path_and_modified_time() {
        let Ok(home) = std::env::var("HOME") else {
            return;
        };
        let path = format!("{home}/projects/workspace/very-long-project-directory/notes");
        let project = Project {
            path: path.clone(),
            name: "notes".into(),
            repo_key: path.clone(),
            git: Some(GitStatus {
                branch: "main".into(),
                changes: 1,
                ahead: 0,
                behind: 0,
                upstream: false,
                modified: 1700000000,
                modified_text: "11-14 22:13".into(),
                ok: true,
            }),
        };
        let app = TestApp::new(50, 8);
        build_with(&app, State::new(vec![project]), commands(), no_roots());
        let text = screen(&app, 8);
        let chunks = wrap_chars(display_path(&path), layout_widths(50).path);
        assert!(chunks.len() >= 2, "expected wrapped path");
        for chunk in &chunks {
            assert!(
                text.contains(chunk.as_str()),
                "missing {chunk:?} in:\n{text}"
            );
        }
        assert!(text.contains("11-14 22:13"), "missing time in:\n{text}");
        assert!(
            !text.contains(&format!("{home}/")),
            "home should be hidden:\n{text}"
        );
    }

    #[test]
    fn render_shows_tree_markers_for_grouped_worktrees() {
        let project = |path: &str, repo_key: &str, branch: &str| Project {
            path: path.into(),
            name: path.rsplit('/').next().unwrap_or(path).into(),
            repo_key: repo_key.into(),
            git: Some(GitStatus {
                branch: branch.into(),
                changes: 1,
                ahead: 0,
                behind: 0,
                upstream: false,
                modified: 1700000000,
                modified_text: "11-14 22:13".into(),
                ok: true,
            }),
        };
        let projects = vec![
            project("/work/alpha-main", "repo-alpha", "main"),
            project("/work/alpha-feat", "repo-alpha", "feat"),
            project("/work/alpha-fix", "repo-alpha", "fix"),
            project("/work/beta", "repo-beta", "main"),
        ];
        let app = TestApp::new(100, 12);
        build_with(&app, State::new(projects), commands(), no_roots());
        let text = screen(&app, 12);
        assert!(text.contains("▸ /work/alpha-feat"), "group head:\n{text}");
        assert!(
            text.contains("  ├ /work/alpha-fix"),
            "middle worktree:\n{text}"
        );
        assert!(
            text.contains("  └ /work/alpha-main"),
            "last worktree:\n{text}"
        );
        assert!(text.contains("  │ fix"), "branch connector:\n{text}");
        assert!(
            !text.contains("▸ /work/beta"),
            "standalone has no marker:\n{text}"
        );
        let frame = app.render();
        for row in 0..12 {
            assert_eq!(
                display_width(&frame.row(row)),
                100,
                "row {row} should fill terminal width exactly:\n{text}"
            );
        }
    }

    #[test]
    fn wheel_moves_selection_with_viewport_and_keeps_scrolling_at_edges() {
        let projects: Vec<Project> = (0..8)
            .flat_map(|_| fixtures())
            .enumerate()
            .map(|(i, mut p)| {
                p.path = format!("{}-{}", p.path, i);
                p.repo_key = p.path.clone();
                p
            })
            .collect();
        let app = TestApp::new(100, 6);
        let state = build_with(&app, State::new(projects), commands(), no_roots());
        state.borrow_mut().visible_rows = 4;
        let first = state.borrow().selected.clone();
        app.scroll(50, 2, false);
        app.scroll(50, 2, true);
        assert!(
            state.borrow().scroll > 0,
            "one wheel down should advance the viewport"
        );
        assert_ne!(
            state.borrow().selected,
            first,
            "wheel should move selection along with the viewport"
        );
        for _ in 0..20 {
            app.scroll(50, 2, true);
        }
        assert_eq!(state.borrow().scroll, 28, "scroll should clamp at bottom");
        let bottom = state.borrow().selected.clone();
        app.press("j");
        assert_ne!(
            state.borrow().selected,
            bottom,
            "j at bottom should still move selection"
        );
        assert_eq!(state.borrow().scroll, 28, "j must not pull viewport away");
        app.press("k");
        assert_eq!(state.borrow().selected, bottom, "k should move back");
        for _ in 0..20 {
            app.scroll(50, 2, false);
        }
        assert_eq!(state.borrow().scroll, 0, "scroll should clamp at top");
        assert_eq!(
            state.borrow().selected,
            first,
            "top should select first item"
        );
        app.press("j");
        assert_ne!(state.borrow().selected, first, "j should still move down");
    }

    #[test]
    fn render_does_not_wrap_status_digits_onto_next_line() {
        let project = |path: &str, key: &str, changes: u32| Project {
            path: path.into(),
            name: path.rsplit('/').next().unwrap_or(path).into(),
            repo_key: key.into(),
            git: Some(GitStatus {
                branch: "main".into(),
                changes,
                ahead: 2,
                behind: 0,
                upstream: true,
                modified: 1700000000,
                modified_text: "12-09 17:50".into(),
                ok: true,
            }),
        };
        let projects = vec![
            project("/work/alpha-feat", "repo-alpha", 12),
            project("/work/alpha-main", "repo-alpha", 0),
        ];
        let app = TestApp::new(80, 8);
        build_with(&app, State::new(projects), commands(), no_roots());
        let text = screen(&app, 8);
        let frame = app.render();
        let rows: Vec<String> = (0..8).map(|r| frame.row(r)).collect();
        for row in &rows {
            assert!(
                display_width(row) <= 80,
                "row must not exceed terminal width:\n{row:?}"
            );
        }
        assert!(
            rows.iter().any(|r| r.contains("● 12 ↑2")),
            "status should stay on one line:\n{text}"
        );
        assert!(
            !rows.iter().any(|r| r.trim() == "12" || r.trim() == "↑2"),
            "status digits/arrows must not wrap onto their own line:\n{text}"
        );
    }

    #[test]
    fn render_wraps_long_branch_and_keeps_meta_on_last_line() {
        let branch = "feat/very-long-branch-name-that-needs-wrapping-across-lines";
        let project = Project {
            path: "/repos/git-tui".into(),
            name: "git-tui".into(),
            repo_key: "/repos/git-tui".into(),
            git: Some(GitStatus {
                branch: branch.into(),
                changes: 1,
                ahead: 0,
                behind: 0,
                upstream: false,
                modified: 1700000000,
                modified_text: "11-14 22:13".into(),
                ok: true,
            }),
        };
        let app = TestApp::new(60, 8);
        build_with(&app, State::new(vec![project]), commands(), no_roots());
        let text = screen(&app, 8);
        let chunks = wrap_chars(branch, layout_widths(60).branch);
        assert!(chunks.len() >= 2, "expected wrapped branch");
        for chunk in &chunks {
            assert!(
                text.contains(chunk.as_str()),
                "missing branch chunk {chunk:?} in:\n{text}"
            );
        }
        assert!(text.contains("11-14 22:13"), "missing time in:\n{text}");
        assert!(text.contains("● 1"), "missing status in:\n{text}");
    }
}
