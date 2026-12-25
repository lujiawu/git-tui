use std::{path::PathBuf, process::Command};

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
    pub git: Option<GitStatus>,
}

impl Project {
    pub fn new(path: PathBuf) -> Self {
        let name = path
            .file_name()
            .unwrap_or(path.as_os_str())
            .to_string_lossy()
            .into_owned();
        Self {
            path: path.to_string_lossy().into_owned(),
            name,
            git: None,
        }
    }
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
