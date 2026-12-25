use std::{collections::HashSet, fs, path::PathBuf};

use crate::git_status::Project;

const SKIP_DIRS: [&str; 3] = [".git", "target", "node_modules"];
const SKIP_PARTS: [&str; 5] = [
    "/cache/",
    "/.cache/",
    "/.old-",
    "/settingsSync",
    "/herdr/plugins",
];

pub fn scan(roots: &[PathBuf]) -> Vec<Project> {
    let mut seen = HashSet::new();
    let mut projects = Vec::new();
    let mut stack: Vec<(PathBuf, bool)> = roots.iter().map(|r| (r.clone(), true)).collect();

    while let Some((dir, at_edge)) = stack.pop() {
        if dir.join(".git").exists()
            && let Ok(canonical) = fs::canonicalize(&dir)
            && seen.insert(canonical.clone())
        {
            projects.push(Project::new(canonical));
        }
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_symlink() || !kind.is_dir() {
                continue;
            }
            let name = entry.file_name();
            let Some(name) = name.to_str() else { continue };
            if SKIP_DIRS.contains(&name) {
                continue;
            }
            let path = entry.path();
            let path_str = path.to_string_lossy();
            if SKIP_PARTS.iter().any(|part| path_str.contains(part)) {
                continue;
            }
            stack.push((path, at_edge && name.starts_with('.')));
        }
    }
    projects.sort_by(|a, b| a.path.cmp(&b.path));
    projects
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scan_finds_nested_repos_and_deduplicates_canonical_paths() {
        let base = std::env::temp_dir().join("gp-scan-test");
        let outer = base.join("outer");
        let inner = outer.join("deep").join("inner");
        let sibling = outer.join("other").join("sibling");
        let ignored = outer.join("target").join("ignored");
        for dir in [&outer, &inner, &sibling, &ignored] {
            fs::create_dir_all(dir.join(".git")).expect("create fake git dir");
        }
        let link = base.join("link-to-outer");
        std::os::unix::fs::symlink(&outer, &link).ok();

        let projects = scan(&[outer.clone(), outer.clone(), link]);
        let paths: Vec<&str> = projects.iter().map(|p| p.path.as_str()).collect();
        assert_eq!(paths.len(), 3);
        assert!(paths.contains(&outer.to_str().unwrap()));
        assert!(paths.contains(&inner.to_str().unwrap()));
        assert!(!paths.iter().any(|p| p.contains("ignored")));
        fs::remove_dir_all(&base).ok();
    }
}
