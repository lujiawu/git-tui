use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GitStatus {
    pub branch: String,
    pub changes: u32,
    pub ahead: u32,
    pub behind: u32,
    pub upstream: bool,
    pub modified: i64,
    pub modified_text: String,
    pub ok: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Project {
    pub path: String,
    pub name: String,
    /// Common git dir shared by the main repo and its worktrees; falls back to `path`.
    pub repo_key: String,
    pub git: Option<GitStatus>,
}

impl Project {
    pub fn new(path: PathBuf) -> Self {
        let name = path
            .file_name()
            .unwrap_or(path.as_os_str())
            .to_string_lossy()
            .into_owned();
        let canonical = fs::canonicalize(&path).unwrap_or(path.clone());
        let repo_key = common_git_dir(&canonical.join(".git"))
            .unwrap_or_else(|| canonical.to_string_lossy().into_owned());
        Self {
            path: path.to_string_lossy().into_owned(),
            name,
            repo_key,
            git: None,
        }
    }
}

/// Resolves the common git dir for both a `.git` directory (main repo) and
/// a `.git` file (`gitdir: ...` in a linked worktree).
fn common_git_dir(git_path: &Path) -> Option<String> {
    if git_path.is_dir() {
        return fs::canonicalize(git_path)
            .ok()
            .map(|p| p.to_string_lossy().into_owned());
    }
    let content = fs::read_to_string(git_path).ok()?;
    let gitdir = content
        .lines()
        .find_map(|line| line.strip_prefix("gitdir:"))
        .map(str::trim)?;
    let gitdir = Path::new(gitdir);
    let gitdir = if gitdir.is_absolute() {
        gitdir.to_path_buf()
    } else {
        git_path.parent()?.join(gitdir)
    };
    let canonical = fs::canonicalize(&gitdir).ok()?;
    let common = canonical
        .parent()
        .filter(|p| p.file_name().is_some_and(|n| n == "worktrees"))
        .and_then(|p| p.parent())
        .unwrap_or(&canonical);
    Some(common.to_string_lossy().into_owned())
}

/// `None` means the initial fetch has not returned yet; `?` means `git status` failed.
pub fn status_text(git: &Option<GitStatus>) -> String {
    let Some(git) = git else { return String::new() };
    if !git.ok {
        return "?".into();
    }
    let mut text = if git.changes > 0 {
        format!("● {}", git.changes)
    } else {
        "✓".into()
    };
    if git.upstream {
        if git.ahead > 0 {
            text.push_str(&format!(" ↑{}", git.ahead));
        }
        if git.behind > 0 {
            text.push_str(&format!(" ↓{}", git.behind));
        }
    }
    text
}

/// Splits status into primary token (`● N` / `✓` / `?`) and upstream arrows (` ↑N ↓N`).
pub fn status_parts(git: &Option<GitStatus>) -> (String, String) {
    let text = status_text(git);
    match text.find(['↑', '↓']) {
        Some(idx) => (
            text[..idx].trim_end().to_owned(),
            format!(" {}", &text[idx..]),
        ),
        None => (text, String::new()),
    }
}

pub fn fetch(path: &str) -> Option<GitStatus> {
    let output = Command::new("git")
        .args(["status", "--porcelain=v1", "-b", "-uall"])
        .current_dir(path)
        .output()
        .ok()?;
    if !output.status.success() {
        return Some(GitStatus {
            branch: String::new(),
            changes: 0,
            ahead: 0,
            behind: 0,
            upstream: false,
            modified: 0,
            modified_text: String::new(),
            ok: false,
        });
    }
    let mut git = parse_status(&String::from_utf8_lossy(&output.stdout));
    let last_commit = Command::new("git")
        .args([
            "log",
            "-1",
            "--format=%ct%x09%cd",
            "--date=format:%m-%d %H:%M",
        ])
        .current_dir(path)
        .output()
        .ok()
        .and_then(|output| {
            let text = String::from_utf8_lossy(&output.stdout);
            let (epoch, label) = text.trim().split_once('\t')?;
            Some((epoch.parse::<i64>().ok()?, label.to_owned()))
        });
    if let Some((modified, modified_text)) = last_commit {
        git.modified = modified;
        git.modified_text = modified_text;
    }
    Some(git)
}

fn parse_status(out: &str) -> GitStatus {
    let mut lines = out.lines();
    let header = lines.next().unwrap_or_default();
    let rest = header.strip_prefix("## ").unwrap_or_default();
    let (head, extra) = rest.split_once(' ').unwrap_or((rest, ""));
    let (upstream_part, branch) = match head.split_once("...") {
        Some((branch, upstream)) => (Some(upstream), branch),
        None => (None, head),
    };
    let mut ahead = 0;
    let mut behind = 0;
    for part in extra.split(['[', ',', ']']) {
        let mut words = part.split_whitespace();
        if let (Some(kind), Some(num)) = (words.next(), words.next()) {
            match kind {
                "ahead" => ahead = num.parse().unwrap_or(0),
                "behind" => behind = num.parse().unwrap_or(0),
                _ => {}
            }
        }
    }
    let upstream = upstream_part.is_some_and(|u| !u.is_empty() && u != "gone");
    let changes = lines.filter(|line| !line.starts_with("## ")).count() as u32;
    GitStatus {
        branch: branch.to_owned(),
        changes,
        ahead,
        behind,
        upstream,
        modified: 0,
        modified_text: String::new(),
        ok: true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn parse_status_counts_all_change_kinds_and_upstream() {
        let out = "## feat/rust-host...origin/feat/rust-host [ahead 2, behind 1]\n M src/main.rs\nA  new.rs\n?? note.txt\n";
        let git = parse_status(out);
        assert_eq!(git.branch, "feat/rust-host");
        assert!(git.upstream);
        assert_eq!(git.changes, 3);
        assert_eq!(git.ahead, 2);
        assert_eq!(git.behind, 1);
        assert_eq!(status_text(&Some(git)), "● 3 ↑2 ↓1");
    }

    #[test]
    fn parse_status_clean_without_upstream_has_no_arrows() {
        let git = parse_status("## main\n");
        assert_eq!(git.branch, "main");
        assert!(!git.upstream);
        assert_eq!(status_text(&Some(git)), "✓");
    }

    #[test]
    fn parse_status_detached_head_uses_head_as_branch() {
        let git = parse_status("## HEAD (no branch)\n");
        assert_eq!(git.branch, "HEAD");
        assert_eq!(status_text(&Some(git)), "✓");
    }

    #[test]
    fn status_parts_preserves_full_status_text() {
        let git = GitStatus {
            branch: "main".into(),
            changes: 12,
            ahead: 2,
            behind: 1,
            upstream: true,
            modified: 0,
            modified_text: String::new(),
            ok: true,
        };
        let (base, remote) = status_parts(&Some(git));
        assert_eq!(format!("{base}{remote}"), "● 12 ↑2 ↓1");

        let clean = GitStatus {
            changes: 0,
            ahead: 1,
            ..GitStatus {
                branch: "main".into(),
                changes: 0,
                ahead: 0,
                behind: 0,
                upstream: true,
                modified: 0,
                modified_text: String::new(),
                ok: true,
            }
        };
        let (base, remote) = status_parts(&Some(clean));
        assert_eq!(format!("{base}{remote}"), "✓ ↑1");
    }

    #[test]
    fn failed_git_status_renders_question_mark() {
        let failed = GitStatus {
            branch: String::new(),
            changes: 0,
            ahead: 0,
            behind: 0,
            upstream: false,
            modified: 0,
            modified_text: String::new(),
            ok: false,
        };
        assert_eq!(status_text(&Some(failed)), "?");
        assert_eq!(status_text(&None), "");
    }

    #[test]
    fn common_git_dir_maps_worktree_and_main_repo_to_same_key() {
        let base = std::env::temp_dir().join(format!("gp-worktree-test-{}", std::process::id()));
        let main = base.join("sources").join("demo");
        let worktree = base.join("lines").join("demo");
        fs::create_dir_all(main.join(".git").join("worktrees").join("demo"))
            .expect("create main git dir and worktree admin dir");
        fs::create_dir_all(&worktree).expect("create worktree dir");
        fs::write(
            worktree.join(".git"),
            format!(
                "gitdir: {}\n",
                main.join(".git").join("worktrees").join("demo").display()
            ),
        )
        .expect("write worktree git file");

        assert_eq!(Project::new(main).repo_key, Project::new(worktree).repo_key);
        fs::remove_dir_all(&base).ok();
    }

    #[test]
    fn fetch_reads_last_commit_time() {
        let dir = std::env::temp_dir().join(format!("gp-fetch-test-{}", std::process::id()));
        fs::create_dir_all(&dir).expect("create temp repo");
        let git = |args: &[&str]| {
            Command::new("git")
                .args(args)
                .current_dir(&dir)
                .status()
                .expect("run git");
        };
        git(&["init", "-q"]);
        git(&[
            "-c",
            "user.name=gp",
            "-c",
            "user.email=gp@test",
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            "init",
        ]);
        let status = fetch(dir.to_str().expect("utf8 path")).expect("git status ok");
        assert!(status.ok);
        assert!(status.modified > 0);
        assert_eq!(status.modified_text.len(), 11, "{}", status.modified_text);
        fs::remove_dir_all(&dir).ok();
    }
}
