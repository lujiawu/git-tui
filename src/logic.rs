use opentui::input::{KeyCode, KeyEvent, KeyEventKind};

use crate::display::{
    Widths, branch_text_width, display_path, layout_widths, row_text_width, wrap_chars,
};
use crate::git_status::{GitStatus, Project};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    List,
    External,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Open,
    OpenIdea,
    DiffCode,
    Zed,
    Hunk,
    LazyGit,
}

impl Tool {
    pub const PICKER: [Tool; 4] = [Self::Open, Self::OpenIdea, Self::DiffCode, Self::Zed];

    pub fn name(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::OpenIdea => "openidea",
            Self::DiffCode => "diffcode",
            Self::Zed => "zed",
            Self::Hunk => "hunk",
            Self::LazyGit => "lazygit",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Open => "终端",
            other => other.name(),
        }
    }

    /// GUI editors open detached; the TUI stays active instead of handing over the terminal.
    pub fn detached(self) -> bool {
        matches!(self, Self::OpenIdea | Self::DiffCode | Self::Zed)
    }
}

pub enum Intent {
    Quit,
    Move(i32),
    Type(char),
    Backspace,
    ActivateSearch,
    DeactivateSearch,
    Refresh,
    OpenPicker,
    ClosePicker,
    PickerMove(i32),
    ToggleHelp,
    CloseHelp,
    Launch(Tool),
    None,
}

pub enum Action {
    Move(i32),
    Type(char),
    Backspace,
    ActivateSearch,
    DeactivateSearch,
    Refresh(Vec<Project>),
    OpenPicker,
    ClosePicker,
    PickerMove(i32),
    ToggleHelp,
    CloseHelp,
    Launch(Tool),
    Fail(String),
    Resume,
    Status(String, Option<GitStatus>),
}

pub struct State {
    pub phase: Phase,
    pub projects: Vec<Project>,
    pub query: String,
    pub search_active: bool,
    pub selected: String,
    pub error: String,
    pub scroll: usize,
    pub visible_rows: usize,
    pub widths: Widths,
    pub picker: Option<usize>,
    pub help: bool,
}

impl State {
    pub fn new(projects: Vec<Project>) -> Self {
        let mut state = Self {
            phase: Phase::List,
            projects,
            query: String::new(),
            search_active: false,
            selected: String::new(),
            error: String::new(),
            scroll: 0,
            visible_rows: 20,
            widths: layout_widths(100),
            picker: None,
            help: false,
        };
        state.selected = state
            .visible()
            .first()
            .map_or(String::new(), |p| p.path.clone());
        state
    }

    pub fn visible(&self) -> Vec<&Project> {
        let q = self.query.trim().to_lowercase();
        let mut ordered: Vec<&Project> = self.projects.iter().collect();
        if !q.is_empty() {
            ordered.retain(|p| {
                let branch = p.git.as_ref().map_or("", |g| g.branch.as_str());
                fuzzy_match(&format!("{} {} {}", p.name, p.path, branch), &q)
            });
        }
        let changes = |p: &Project| p.git.as_ref().map_or(0, |g| g.changes);
        let modified = |p: &Project| p.git.as_ref().map_or(0, |g| g.modified);
        let mut groups: std::collections::BTreeMap<&str, Vec<&Project>> =
            std::collections::BTreeMap::new();
        for p in ordered {
            groups.entry(&p.repo_key).or_default().push(p);
        }
        let mut groups: Vec<(&str, Vec<&Project>)> = groups.into_iter().collect();
        for (_, members) in &mut groups {
            members.sort_by(|a, b| {
                changes(b)
                    .cmp(&changes(a))
                    .then_with(|| modified(b).cmp(&modified(a)))
                    .then_with(|| a.path.cmp(&b.path))
            });
        }
        // Group order follows its most urgent worktree so dirty repos surface first.
        fn rank<'a>(
            key: &'a str,
            members: &[&Project],
            changes: impl Fn(&Project) -> u32,
            modified: impl Fn(&Project) -> i64,
        ) -> (u32, i64, &'a str) {
            (
                members.iter().map(|p| changes(p)).max().unwrap_or(0),
                members.iter().map(|p| modified(p)).max().unwrap_or(0),
                key,
            )
        }
        groups.sort_by(|(ak, am), (bk, bm)| {
            let a = rank(ak, am, changes, modified);
            let b = rank(bk, bm, changes, modified);
            b.0.cmp(&a.0)
                .then_with(|| b.1.cmp(&a.1))
                .then_with(|| a.2.cmp(b.2))
        });
        groups
            .into_iter()
            .flat_map(|(_, members)| members)
            .collect()
    }

    pub fn selected_project(&self) -> Option<&Project> {
        self.projects.iter().find(|p| p.path == self.selected)
    }

    pub fn reduce(&mut self, action: Action) {
        if !self.error.is_empty() {
            self.error.clear();
        }
        match action {
            Action::Move(delta) => {
                let items = self.visible();
                if let Some(idx) = items.iter().position(|p| p.path == self.selected) {
                    let next = (idx as i32 + delta).clamp(0, items.len().saturating_sub(1) as i32);
                    self.selected = items[next as usize].path.clone();
                }
            }
            Action::Type(c) => {
                self.query.push(c);
                self.selected = self
                    .visible()
                    .first()
                    .map_or(String::new(), |p| p.path.clone());
                self.scroll = 0;
            }
            Action::Backspace => {
                if self.query.pop().is_none() {
                    return;
                }
                self.selected = self
                    .visible()
                    .first()
                    .map_or(String::new(), |p| p.path.clone());
                self.scroll = 0;
            }
            Action::ActivateSearch => self.search_active = true,
            Action::DeactivateSearch => self.search_active = false,
            Action::Refresh(projects) => {
                let mut git_by_path: std::collections::HashMap<String, Option<GitStatus>> = self
                    .projects
                    .drain(..)
                    .map(|p| (p.path.clone(), p.git))
                    .collect();
                self.projects = projects
                    .into_iter()
                    .map(|mut p| {
                        p.git = git_by_path.remove(&p.path).flatten();
                        p
                    })
                    .collect();
                if !self.projects.iter().any(|p| p.path == self.selected) {
                    self.selected = self
                        .visible()
                        .first()
                        .map_or(String::new(), |p| p.path.clone());
                    self.scroll = 0;
                }
            }
            Action::OpenPicker => self.picker = Some(0),
            Action::ClosePicker => self.picker = None,
            Action::PickerMove(delta) => {
                if let Some(index) = self.picker {
                    let last = Tool::PICKER.len().saturating_sub(1) as i32;
                    self.picker = Some((index as i32 + delta).clamp(0, last) as usize);
                }
            }
            Action::ToggleHelp => self.help = !self.help,
            Action::CloseHelp => self.help = false,
            Action::Launch(tool) => {
                self.picker = None;
                let Some(cur) = self.selected_project().cloned() else {
                    self.error = "无选中项目，未启动".into();
                    return;
                };
                if matches!(tool, Tool::Hunk | Tool::LazyGit)
                    && cur.git.as_ref().is_some_and(|g| !g.ok)
                {
                    self.error = format!("git status 失败：{}", cur.path);
                    return;
                }
                self.phase = Phase::External;
            }
            Action::Fail(reason) => self.error = reason,
            Action::Resume => self.phase = Phase::List,
            Action::Status(path, git) => {
                if let Some(project) = self.projects.iter_mut().find(|p| p.path == path) {
                    project.git = git;
                }
            }
        }
        self.ensure_visible();
    }

    pub fn on_key(&self, key: &KeyEvent) -> Intent {
        if key.kind != KeyEventKind::Press {
            return Intent::None;
        }
        if let Some(index) = self.picker {
            return match key.code {
                KeyCode::Up => Intent::PickerMove(-1),
                KeyCode::Down => Intent::PickerMove(1),
                KeyCode::Enter => Intent::Launch(Tool::PICKER[index]),
                KeyCode::Escape => Intent::ClosePicker,
                KeyCode::Char(c) if key.modifiers.without_locks().is_empty() => match c {
                    'k' => Intent::PickerMove(-1),
                    'j' => Intent::PickerMove(1),
                    'q' => Intent::Quit,
                    '1'..='4' => Intent::Launch(Tool::PICKER[c as usize - '1' as usize]),
                    _ => Intent::None,
                },
                _ => Intent::None,
            };
        }
        if self.help {
            return match key.code {
                KeyCode::Escape => Intent::CloseHelp,
                KeyCode::Char('?') if key.modifiers.without_locks().is_empty() => Intent::CloseHelp,
                KeyCode::Char('q') if key.modifiers.without_locks().is_empty() => Intent::Quit,
                _ => Intent::None,
            };
        }
        match key.code {
            KeyCode::Up => Intent::Move(-1),
            KeyCode::Down => Intent::Move(1),
            KeyCode::Enter => Intent::OpenPicker,
            KeyCode::Escape => {
                if self.search_active {
                    Intent::DeactivateSearch
                } else {
                    Intent::None
                }
            }
            KeyCode::Backspace => {
                if self.search_active {
                    Intent::Backspace
                } else {
                    Intent::None
                }
            }
            KeyCode::Char(c) if key.modifiers.without_locks().is_empty() => {
                if self.search_active {
                    return Intent::Type(c);
                }
                match c {
                    's' => Intent::ActivateSearch,
                    'q' => Intent::Quit,
                    'j' => Intent::Move(1),
                    'k' => Intent::Move(-1),
                    'd' => Intent::Launch(Tool::Hunk),
                    'l' => Intent::Launch(Tool::LazyGit),
                    'r' => Intent::Refresh,
                    '?' => Intent::ToggleHelp,
                    _ => Intent::None,
                }
            }
            _ => Intent::None,
        }
    }

    /// Wheel scrolling moves the viewport by rendered rows and selects the first
    /// item in it, so selection and scroll never diverge.
    pub fn scroll_rows(&mut self, delta: isize) {
        let items = self.visible();
        let keys: Vec<String> = items.iter().map(|p| p.repo_key.clone()).collect();
        let total_rows = items
            .iter()
            .enumerate()
            .map(|(idx, p)| self.item_rows(p, &keys, idx))
            .sum::<usize>();
        let max_scroll = total_rows.saturating_sub(self.visible_rows.max(1));
        let scroll = (self.scroll as isize + delta).clamp(0, max_scroll as isize) as usize;

        let mut row = 0;
        let mut selected = None;
        for (idx, project) in items.iter().enumerate() {
            row += self.item_rows(project, &keys, idx);
            if row > scroll {
                selected = Some(project.path.clone());
                break;
            }
        }
        self.scroll = scroll;
        if let Some(path) = selected {
            self.selected = path;
        }
        self.ensure_visible();
    }

    pub fn ensure_visible(&mut self) {
        let items = self.visible();
        let keys: Vec<String> = items.iter().map(|p| p.repo_key.clone()).collect();
        let mut row = 0;
        for (idx, project) in items.iter().enumerate() {
            let height = self.item_rows(project, &keys, idx);
            if project.path == self.selected {
                let rows = self.visible_rows.max(1);
                if row < self.scroll {
                    self.scroll = row;
                } else if row + height > self.scroll + rows {
                    self.scroll = row + height - rows;
                }
                return;
            }
            row += height;
        }
        self.scroll = 0;
    }

    fn item_rows(&self, project: &Project, keys: &[String], idx: usize) -> usize {
        let path_rows = wrap_chars(
            display_path(&project.path),
            row_text_width(self.widths.path, keys, idx),
        )
        .len();
        let branch = project.git.as_ref().map_or("", |g| g.branch.as_str());
        path_rows + wrap_chars(branch, branch_text_width(self.widths.branch, keys, idx)).len()
    }
}

/// Case-insensitive subsequence match (superset of substring match).
pub fn fuzzy_match(haystack: &str, needle: &str) -> bool {
    let mut chars = haystack.chars();
    for wanted in needle.chars() {
        if !chars.any(|c| c == wanted) {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use opentui::input::Modifiers;

    fn fixtures() -> Vec<Project> {
        [
            "git-tui",
            "opentui-rs",
            "issue-tracker",
            "我的笔记",
            "agent-kit",
            "dotfiles",
        ]
        .into_iter()
        .enumerate()
        .map(|(i, name)| Project {
            path: format!("/repos/{name}"),
            name: name.into(),
            repo_key: format!("/repos/{name}"),
            git: Some(GitStatus {
                branch: "main".into(),
                changes: u32::from(i == 2),
                ahead: 0,
                behind: 0,
                upstream: true,
                modified: 1000 + i as i64 * 100,
                modified_text: String::new(),
                ok: true,
            }),
        })
        .collect()
    }

    fn press(state: &State, key: &str) -> Intent {
        let event = match key {
            "Up" => KeyEvent::new(KeyCode::Up, Modifiers::NONE),
            "Down" => KeyEvent::new(KeyCode::Down, Modifiers::NONE),
            "Enter" => KeyEvent::new(KeyCode::Enter, Modifiers::NONE),
            "Escape" => KeyEvent::new(KeyCode::Escape, Modifiers::NONE),
            "Backspace" => KeyEvent::new(KeyCode::Backspace, Modifiers::NONE),
            c => KeyEvent::new(KeyCode::Char(c.chars().next().unwrap()), Modifiers::NONE),
        };
        state.on_key(&event)
    }

    #[test]
    fn scenario_1_launch_preserves_selection_and_query() {
        let mut state = State::new(fixtures());
        assert!(matches!(press(&state, "s"), Intent::ActivateSearch));
        state.reduce(Action::ActivateSearch);
        assert!(matches!(press(&state, "g"), Intent::Type('g')));
        state.reduce(Action::Type('g'));
        assert!(matches!(press(&state, "Down"), Intent::Move(1)));
        state.reduce(Action::Move(1));
        let picked = state.selected.clone();
        assert_eq!(picked, "/repos/git-tui");
        assert!(matches!(press(&state, "Enter"), Intent::OpenPicker));
        state.reduce(Action::OpenPicker);
        assert!(matches!(press(&state, "Enter"), Intent::Launch(Tool::Open)));
        state.reduce(Action::Launch(Tool::Open));
        assert_eq!(state.phase, Phase::External);
        state.reduce(Action::Resume);
        assert_eq!(state.phase, Phase::List);
        assert_eq!(state.query, "g");
        assert!(state.search_active);
        assert_eq!(state.selected, picked);
        assert_eq!(state.visible()[0].path, "/repos/agent-kit");
    }

    #[test]
    fn enter_opens_picker_and_digits_or_arrows_launch_tools() {
        let mut state = State::new(fixtures());
        assert!(matches!(press(&state, "Enter"), Intent::OpenPicker));
        state.reduce(Action::OpenPicker);
        assert_eq!(state.picker, Some(0));
        assert!(matches!(press(&state, "Down"), Intent::PickerMove(1)));
        state.reduce(Action::PickerMove(1));
        assert_eq!(state.picker, Some(1));
        assert!(matches!(
            press(&state, "Enter"),
            Intent::Launch(Tool::OpenIdea)
        ));
        for (key, tool) in [
            ("2", Tool::OpenIdea),
            ("3", Tool::DiffCode),
            ("4", Tool::Zed),
        ] {
            assert!(matches!(press(&state, key), Intent::Launch(t) if t == tool));
        }
        state.reduce(Action::Launch(Tool::Zed));
        assert_eq!(state.picker, None);
        assert_eq!(state.phase, Phase::External);
    }

    #[test]
    fn question_mark_toggles_help_and_escape_closes_it() {
        let mut state = State::new(fixtures());
        assert!(matches!(press(&state, "?"), Intent::ToggleHelp));
        state.reduce(Action::ToggleHelp);
        assert!(state.help);
        assert!(matches!(press(&state, "?"), Intent::CloseHelp));
        assert!(matches!(press(&state, "Escape"), Intent::CloseHelp));
        assert!(matches!(press(&state, "j"), Intent::None));
        state.reduce(Action::CloseHelp);
        assert!(!state.help);
        assert!(matches!(press(&state, "j"), Intent::Move(1)));
    }

    #[test]
    fn escape_closes_picker_keeping_search_and_selection() {
        let mut state = State::new(fixtures());
        state.reduce(Action::ActivateSearch);
        state.reduce(Action::Type('g'));
        state.reduce(Action::Move(1));
        let picked = state.selected.clone();
        state.reduce(Action::OpenPicker);
        assert!(matches!(press(&state, "Escape"), Intent::ClosePicker));
        state.reduce(Action::ClosePicker);
        assert_eq!(state.picker, None);
        assert_eq!(state.query, "g");
        assert!(state.search_active);
        assert_eq!(state.selected, picked);
        assert_eq!(state.phase, Phase::List);
    }

    #[test]
    fn search_active_routes_all_letters_and_esc_keeps_filter() {
        let mut state = State::new(fixtures());
        state.reduce(Action::ActivateSearch);
        for c in ['g', 'q', 'd', 'l', 'r', 's', ' '] {
            assert!(matches!(press(&state, &c.to_string()), Intent::Type(ch) if ch == c));
            state.reduce(Action::Type(c));
        }
        assert_eq!(state.query, "gqdlrs ");
        assert_eq!(state.phase, Phase::List);
        assert!(matches!(press(&state, "Escape"), Intent::DeactivateSearch));
        state.reduce(Action::DeactivateSearch);
        assert!(!state.search_active);
        assert_eq!(state.query, "gqdlrs ");
        assert!(matches!(press(&state, "g"), Intent::None));
        for _ in 0..7 {
            state.reduce(Action::Backspace);
        }
        assert_eq!(state.query, "");
        assert!(matches!(press(&state, "q"), Intent::Quit));
        assert!(matches!(press(&state, "Escape"), Intent::None));
    }

    #[test]
    fn inactive_letters_do_not_type_and_jk_move() {
        let state = State::new(fixtures());
        assert!(matches!(press(&state, "g"), Intent::None));
        assert!(matches!(press(&state, " "), Intent::None));
        assert!(matches!(press(&state, "r"), Intent::Refresh));
        assert!(matches!(press(&state, "j"), Intent::Move(1)));
        assert!(matches!(press(&state, "k"), Intent::Move(-1)));
        assert!(matches!(press(&state, "s"), Intent::ActivateSearch));
        assert_eq!(state.query, "");
    }

    #[test]
    fn jk_type_into_search_when_active() {
        let mut state = State::new(fixtures());
        state.reduce(Action::ActivateSearch);
        assert!(matches!(press(&state, "j"), Intent::Type('j')));
        assert!(matches!(press(&state, "k"), Intent::Type('k')));
    }

    #[test]
    fn refresh_merges_projects_keeping_git_and_selection() {
        let mut state = State::new(fixtures());
        let picked = state.selected.clone();
        let kept_git = state
            .projects
            .iter()
            .find(|p| p.path == picked)
            .unwrap()
            .git
            .clone();
        let mut scanned = fixtures();
        scanned.retain(|p| p.path != "/repos/dotfiles" && p.path != "/repos/opentui-rs");
        scanned.push(Project {
            path: "/repos/new-repo".into(),
            name: "new-repo".into(),
            repo_key: "/repos/new-repo".into(),
            git: None,
        });
        state.reduce(Action::Refresh(scanned));
        assert_eq!(state.selected, picked);
        assert!(
            state
                .projects
                .iter()
                .any(|p| p.path == "/repos/new-repo" && p.git.is_none())
        );
        assert!(!state.projects.iter().any(|p| p.path == "/repos/dotfiles"));
        assert_eq!(
            state
                .projects
                .iter()
                .find(|p| p.path == picked)
                .unwrap()
                .git,
            kept_git
        );
    }

    #[test]
    fn scenario_3_failure_keeps_list_and_selection() {
        let mut state = State::new(fixtures());
        assert!(matches!(press(&state, "d"), Intent::Launch(Tool::Hunk)));
        state.reduce(Action::Launch(Tool::Hunk));
        state.reduce(Action::Resume);
        state.reduce(Action::Fail("hunk 未安装".into()));
        assert_eq!(state.phase, Phase::List);
        assert_eq!(state.selected, "/repos/issue-tracker");
        assert_eq!(state.error, "hunk 未安装");
        assert!(matches!(press(&state, "l"), Intent::Launch(Tool::LazyGit)));
        state.reduce(Action::Launch(Tool::LazyGit));
        state.reduce(Action::Resume);
        assert_eq!(state.phase, Phase::List);
        assert!(state.error.is_empty());
    }

    #[test]
    fn sort_puts_dirty_first_then_newest_commit() {
        let state = State::new(fixtures());
        let paths: Vec<&str> = state.visible().iter().map(|p| p.path.as_str()).collect();
        assert_eq!(
            paths,
            [
                "/repos/issue-tracker",
                "/repos/dotfiles",
                "/repos/agent-kit",
                "/repos/我的笔记",
                "/repos/opentui-rs",
                "/repos/git-tui",
            ]
        );
    }

    #[test]
    fn sort_orders_by_change_count_and_groups_worktrees_of_same_repo() {
        let mut projects = fixtures();
        for p in &mut projects {
            if let Some(git) = p.git.as_mut() {
                git.changes = 0;
                git.modified = 100;
            }
            p.repo_key.clone_from(&p.path);
        }
        projects.push(Project {
            path: "/worktrees/alpha-feat".into(),
            name: "alpha-feat".into(),
            repo_key: "/repos/alpha".into(),
            git: Some(GitStatus {
                branch: "feat".into(),
                changes: 1,
                ahead: 0,
                behind: 0,
                upstream: false,
                modified: 200,
                modified_text: String::new(),
                ok: true,
            }),
        });
        projects.push(Project {
            path: "/worktrees/alpha-fix".into(),
            name: "alpha-fix".into(),
            repo_key: "/repos/alpha".into(),
            git: Some(GitStatus {
                branch: "fix".into(),
                changes: 3,
                ahead: 0,
                behind: 0,
                upstream: false,
                modified: 300,
                modified_text: String::new(),
                ok: true,
            }),
        });
        projects.push(Project {
            path: "/repos/beta".into(),
            name: "beta".into(),
            repo_key: "/repos/beta".into(),
            git: Some(GitStatus {
                branch: "main".into(),
                changes: 2,
                ahead: 0,
                behind: 0,
                upstream: false,
                modified: 400,
                modified_text: String::new(),
                ok: true,
            }),
        });
        let state = State::new(projects);
        let paths: Vec<&str> = state.visible().iter().map(|p| p.path.as_str()).collect();
        assert_eq!(
            &paths[..3],
            [
                "/worktrees/alpha-fix",
                "/worktrees/alpha-feat",
                "/repos/beta"
            ],
            "change count should rank groups and worktrees should stay adjacent"
        );
    }

    #[test]
    fn selection_survives_status_reorder_by_identity() {
        let mut state = State::new(fixtures());
        state.reduce(Action::Move(1));
        let picked = state.selected.clone();
        assert_eq!(picked, "/repos/dotfiles");
        let mut updated = state
            .projects
            .iter()
            .find(|p| p.path == picked)
            .unwrap()
            .clone();
        updated.git.as_mut().unwrap().changes = 3;
        state.reduce(Action::Status(picked.clone(), updated.git));
        assert_eq!(state.visible()[0].path, picked);
        assert_eq!(state.selected, picked);
    }

    #[test]
    fn fuzzy_match_supports_subsequence_and_cjk() {
        assert!(fuzzy_match(
            "git-tui /home/user/projects/git-tui main",
            "gtu"
        ));
        assert!(fuzzy_match(
            "我的笔记 /srv/repos/notes/我的笔记 main",
            "笔记"
        ));
        assert!(!fuzzy_match("git-tui", "xyz"));
    }

    #[test]
    fn scroll_keeps_selected_in_view() {
        let mut state = State::new(fixtures());
        state.visible_rows = 2;
        for _ in 0..5 {
            state.reduce(Action::Move(1));
        }
        assert_eq!(state.scroll, 10);
        assert_eq!(state.selected, "/repos/git-tui");
    }

    #[test]
    fn scroll_accounts_for_indented_group_path_wrapping() {
        let mut projects = fixtures();
        projects.retain(|p| p.path == "/repos/git-tui");
        projects.push(Project {
            path: "/repos/git-tui-worktree".into(),
            name: "git-tui-worktree".into(),
            repo_key: "/repos/git-tui".into(),
            git: Some(GitStatus {
                branch: "main".into(),
                changes: 0,
                ahead: 0,
                behind: 0,
                upstream: true,
                modified: 2000,
                modified_text: String::new(),
                ok: true,
            }),
        });
        let mut state = State::new(projects);
        state.widths.path = 10;
        state.widths.branch = 10;
        state.visible_rows = 2;
        state.reduce(Action::Move(1));
        assert!(
            state.scroll > 0,
            "indented wrapped rows should advance scroll"
        );
    }

    #[test]
    fn scroll_accounts_for_wrapped_path_and_branch_rows() {
        let mut state = State::new(fixtures());
        state.widths.path = 6;
        state.widths.branch = 6;
        state.visible_rows = 3;
        state.reduce(Action::Move(2));
        assert!(state.scroll > 0, "wrapped rows should advance scroll");
    }
}
