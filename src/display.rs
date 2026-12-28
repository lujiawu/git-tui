use std::env;

pub const MARKER_WIDTH: usize = 2;
pub const TIME_WIDTH: usize = 11;
pub const STATUS_WIDTH: usize = 14;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Widths {
    pub time: usize,
    pub branch: usize,
    pub path: usize,
    pub meta: usize,
}

pub fn layout_widths(width: usize) -> Widths {
    let time = if width >= 50 { TIME_WIDTH } else { 0 };
    let meta = (if time > 0 { time + 1 } else { 0 }) + STATUS_WIDTH;
    let path = width.saturating_sub(MARKER_WIDTH).max(1);
    let branch = path.saturating_sub(meta).max(1);
    Widths {
        time,
        branch,
        path,
        meta,
    }
}

/// Extra display cells a grouped member's prefix consumes beyond `MARKER_WIDTH`.
pub const GROUP_INDENT: usize = 2;

/// Contiguous range `[start, end)` of projects sharing `repo_key` around `idx`.
pub fn group_span(keys: &[String], idx: usize) -> (usize, usize) {
    let key = &keys[idx];
    let start = keys[..idx]
        .iter()
        .rposition(|k| k != key)
        .map_or(0, |i| i + 1);
    let end = keys[idx..]
        .iter()
        .position(|k| k != key)
        .map_or(keys.len(), |i| idx + i);
    (start, end)
}

/// Path-row prefix: `▸ ` group head (accent), `  ├ ` / `  └ ` members,
/// `> ` / `  ` for standalone projects. Selection is shown by background/foreground.
pub fn group_marker(
    selected: bool,
    group_size: usize,
    index_in_group: usize,
) -> (&'static str, bool) {
    if group_size < 2 {
        return (if selected { "> " } else { "  " }, false);
    }
    if index_in_group == 0 {
        ("▸ ", true)
    } else if index_in_group + 1 == group_size {
        ("  └ ", false)
    } else {
        ("  ├ ", false)
    }
}

/// Branch-row prefix: continues the group's vertical line under the head's text.
pub fn branch_marker(group_size: usize, index_in_group: usize) -> &'static str {
    if group_size < 2 {
        return "  ";
    }
    if index_in_group == 0 {
        "  │ "
    } else if index_in_group + 1 == group_size {
        "    "
    } else {
        "  │ "
    }
}

/// Extra prefix cells for a project at `idx`, shared by rendering and scrolling.
pub fn group_indent(keys: &[String], idx: usize) -> usize {
    let (start, end) = group_span(keys, idx);
    if end - start > 1 && idx > start {
        GROUP_INDENT
    } else {
        0
    }
}

/// Wrap width for a project's path at `idx`, shared by rendering and scrolling.
/// `base` is already the width after `MARKER_WIDTH`, so only group indent is deducted.
pub fn row_text_width(base: usize, keys: &[String], idx: usize) -> usize {
    base.saturating_sub(group_indent(keys, idx))
}

/// Wrap width for a project's branch at `idx`: every branch row in a group has a
/// 4-cell marker (`  │ ` / `    `), including the group head.
pub fn branch_text_width(base: usize, keys: &[String], idx: usize) -> usize {
    let (start, end) = group_span(keys, idx);
    if end - start > 1 {
        base.saturating_sub(GROUP_INDENT)
    } else {
        base
    }
}

pub fn display_path(path: &str) -> &str {
    env::var_os("HOME").map_or(path, |home| home_relative(path, &home.to_string_lossy()))
}

pub fn home_relative<'a>(path: &'a str, home: &str) -> &'a str {
    let home = home.trim_end_matches('/');
    if home.is_empty() {
        return path;
    }
    if path == home {
        return "~";
    }
    path.strip_prefix(home)
        .and_then(|rest| rest.strip_prefix('/'))
        .unwrap_or(path)
}

pub fn char_width(c: char) -> usize {
    let u = c as u32;
    if (0x1100..=0x115F).contains(&u)
        || ((0x2E80..=0xA4CF).contains(&u) && u != 0x303F)
        || (0xAC00..=0xD7A3).contains(&u)
        || (0xF900..=0xFAFF).contains(&u)
        || (0xFE10..=0xFE19).contains(&u)
        || (0xFE30..=0xFE6F).contains(&u)
        || (0xFF00..=0xFF60).contains(&u)
        || (0xFFE0..=0xFFE6).contains(&u)
        || (0x1F300..=0x1FAFF).contains(&u)
        || (0x20000..=0x3FFFD).contains(&u)
    {
        2
    } else {
        1
    }
}

pub fn display_width(text: &str) -> usize {
    text.chars().map(char_width).sum()
}

pub fn truncate_right(text: &str, max: usize) -> String {
    if display_width(text) <= max {
        return text.to_owned();
    }
    if max <= 1 {
        return "…".into();
    }
    let mut out = String::new();
    let mut width = 0;
    for c in text.chars() {
        let cw = char_width(c);
        if width + cw + 1 > max {
            break;
        }
        out.push(c);
        width += cw;
    }
    out.push('…');
    out
}

pub fn wrap_chars(text: &str, max: usize) -> Vec<String> {
    if max == 0 || text.is_empty() {
        return vec![text.to_owned()];
    }
    let mut chunks = vec![String::new()];
    let mut width = 0;
    for c in text.chars() {
        let cw = char_width(c);
        if cw > max {
            continue;
        }
        if width + cw > max {
            chunks.push(String::new());
            width = 0;
        }
        chunks.last_mut().expect("chunks is never empty").push(c);
        width += cw;
    }
    chunks
}

pub fn ellipsis_left(text: &str, max: usize) -> String {
    if display_width(text) <= max {
        return text.to_owned();
    }
    if max <= 1 {
        return "…".into();
    }
    let chars: Vec<char> = text.chars().collect();
    let mut start = chars.len();
    let mut width = 0;
    while start > 0 {
        let cw = char_width(chars[start - 1]);
        if width + cw + 1 > max {
            break;
        }
        width += cw;
        start -= 1;
    }
    let mut out = String::from("…");
    out.extend(&chars[start..]);
    out
}

pub fn pad_right(text: &str, width: usize) -> String {
    format!(
        "{}{}",
        text,
        " ".repeat(width.saturating_sub(display_width(text)))
    )
}

pub fn pad_left(text: &str, width: usize) -> String {
    format!(
        "{}{}",
        " ".repeat(width.saturating_sub(display_width(text))),
        text
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn home_relative_strips_home_prefix_only() {
        assert_eq!(home_relative("/home/u/repos/a", "/home/u"), "repos/a");
        assert_eq!(home_relative("/home/u", "/home/u/"), "~");
        assert_eq!(home_relative("/srv/repos/a", "/home/u"), "/srv/repos/a");
    }

    #[test]
    fn wrap_chars_respects_cjk_display_width() {
        assert_eq!(wrap_chars("我的笔记repo", 7), ["我的笔", "记repo"]);
        assert_eq!(wrap_chars("我的笔记repo", 8), ["我的笔记", "repo"]);
        assert_eq!(wrap_chars("", 8), [""]);
    }

    #[test]
    fn group_markers_align_tree_under_group_head_text() {
        assert_eq!(group_marker(false, 1, 0), ("  ", false));
        assert_eq!(group_marker(true, 3, 1), ("  ├ ", false));
        assert_eq!(group_marker(true, 1, 0), ("> ", false));
        assert_eq!(group_marker(false, 3, 0), ("▸ ", true));
        assert_eq!(group_marker(false, 3, 1), ("  ├ ", false));
        assert_eq!(group_marker(false, 3, 2), ("  └ ", false));
        assert_eq!(branch_marker(3, 0), "  │ ");
        assert_eq!(branch_marker(3, 1), "  │ ");
        assert_eq!(branch_marker(3, 2), "    ");
        assert_eq!(branch_marker(1, 0), "  ");
    }

    #[test]
    fn group_span_and_row_text_width_share_indent_rule() {
        let keys = vec!["a".into(), "b".into(), "b".into(), "c".into()];
        assert_eq!(group_span(&keys, 0), (0, 1));
        assert_eq!(group_span(&keys, 1), (1, 3));
        assert_eq!(group_span(&keys, 2), (1, 3));
        assert_eq!(row_text_width(30, &keys, 1), 30);
        assert_eq!(row_text_width(30, &keys, 2), 28);
        assert_eq!(row_text_width(1, &keys, 2), 0);
    }

    #[test]
    fn layout_widths_fills_terminal_width_without_overflow() {
        for width in [20, 50, 70, 80, 100, 160] {
            let w = layout_widths(width);
            assert_eq!(MARKER_WIDTH + w.path, width);
            assert_eq!(MARKER_WIDTH + w.branch + w.meta, width);
        }
    }
}
