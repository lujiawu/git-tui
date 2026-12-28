use std::{
    env, fs,
    path::{Path, PathBuf},
};

pub struct Config {
    pub roots: Vec<PathBuf>,
    pub commands: Commands,
}

pub struct Commands {
    pub open: String,
    pub openidea: String,
    pub diffcode: String,
    pub zed: String,
    pub hunk: String,
    pub lazygit: String,
}

pub fn config_path() -> PathBuf {
    let base = env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env::var_os("HOME").unwrap_or_default()).join(".config"));
    base.join("gp").join("config.toml")
}

pub fn load() -> Result<Config, String> {
    let path = config_path();
    let raw =
        fs::read_to_string(&path).map_err(|e| format!("无法读取配置 {}：{e}", path.display()))?;
    parse(&raw)
}

fn parse(raw: &str) -> Result<Config, String> {
    let value: toml::Value = toml::from_str(raw).map_err(|e| format!("配置解析失败：{e}"))?;
    let roots = value
        .get("roots")
        .and_then(toml::Value::as_array)
        .ok_or_else(|| "配置缺少 roots 数组".to_owned())?;
    let mut seen = std::collections::HashSet::new();
    let mut resolved = Vec::new();
    for root in roots {
        let Some(raw_root) = root.as_str() else {
            return Err("roots 必须为字符串数组".to_owned());
        };
        let expanded = expand(raw_root);
        if expanded.is_empty() {
            continue;
        }
        if let Ok(canonical) = fs::canonicalize(&expanded)
            && seen.insert(canonical.clone())
        {
            resolved.push(canonical);
        }
    }
    if resolved.is_empty() {
        return Err("roots 中没有可访问的扫描根目录，请检查配置".to_owned());
    }
    let commands = match value.get("commands") {
        None => Commands {
            open: "$SHELL".into(),
            openidea: "openidea".into(),
            diffcode: "diffcode".into(),
            zed: "zed".into(),
            hunk: "hunk diff".into(),
            lazygit: "lazygit".into(),
        },
        Some(table) => {
            let get = |key: &str, default: &str| -> Result<String, String> {
                match table.get(key) {
                    None => Ok(default.into()),
                    Some(toml::Value::String(s)) => Ok(s.clone()),
                    Some(_) => Err(format!("commands.{key} 必须为字符串")),
                }
            };
            Commands {
                open: get("open", "$SHELL")?,
                openidea: get("openidea", "openidea")?,
                diffcode: get("diffcode", "diffcode")?,
                zed: get("zed", "zed")?,
                hunk: get("hunk", "hunk diff")?,
                lazygit: get("lazygit", "lazygit")?,
            }
        }
    };
    Ok(Config {
        roots: resolved,
        commands,
    })
}

pub fn expand(input: &str) -> String {
    let mut out = String::new();
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '~' && out.is_empty() {
            if let Some(home) = env::var_os("HOME") {
                out.push_str(&home.to_string_lossy());
            } else {
                out.push('~');
            }
        } else if c == '$' {
            let braced = chars.peek() == Some(&'{');
            if braced {
                chars.next();
            }
            let mut name = String::new();
            while let Some(&next) = chars.peek() {
                if next.is_ascii_alphanumeric() || next == '_' {
                    name.push(next);
                    chars.next();
                } else {
                    break;
                }
            }
            if braced && chars.peek() == Some(&'}') {
                chars.next();
            }
            if name.is_empty() {
                out.push('$');
            } else if let Ok(val) = env::var(&name) {
                out.push_str(&val);
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn program_token(expanded: &str) -> Option<&str> {
    expanded.split_whitespace().find(|token| {
        let Some((name, _)) = token.split_once('=') else {
            return true;
        };
        !(name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') && !name.is_empty())
    })
}

/// Checks the first token of a configured command before handing the terminal to it.
pub fn program_available(command: &str) -> bool {
    let expanded = expand(command);
    let Some(program) = program_token(&expanded) else {
        return false;
    };
    if program.contains('/') {
        return Path::new(program).is_file();
    }
    let Some(path) = env::var_os("PATH") else {
        return false;
    };
    env::split_paths(&path).any(|dir| dir.join(program).is_file())
}

pub fn command_program(command: &str) -> String {
    let expanded = expand(command);
    program_token(&expanded).unwrap_or_default().to_owned()
}

pub fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_requires_roots_and_provides_default_commands() {
        let cfg = parse("roots = [\".\"]\n").expect("valid config");
        assert_eq!(cfg.roots.len(), 1);
        assert_eq!(cfg.commands.open, "$SHELL");
        assert_eq!(cfg.commands.openidea, "openidea");
        assert_eq!(cfg.commands.diffcode, "diffcode");
        assert_eq!(cfg.commands.zed, "zed");
        assert_eq!(cfg.commands.hunk, "hunk diff");
        assert_eq!(cfg.commands.lazygit, "lazygit");
    }

    #[test]
    fn parse_overrides_commands_and_deduplicates_canonical_roots() {
        let dir = std::env::temp_dir().join("gp-config-test");
        fs::create_dir_all(&dir).expect("create temp dir");
        let raw = format!(
            "roots = [\"{}\", \"{}/.\"]\n[commands]\nopen = \"fish\"\nhunk = \"my-hunk\"\nzed = \"zed --wait\"\n",
            dir.display(),
            dir.display()
        );
        let cfg = parse(&raw).expect("valid config");
        assert_eq!(cfg.roots.len(), 1);
        assert_eq!(cfg.commands.open, "fish");
        assert_eq!(cfg.commands.hunk, "my-hunk");
        assert_eq!(cfg.commands.zed, "zed --wait");
        assert_eq!(cfg.commands.openidea, "openidea");
        assert_eq!(cfg.commands.lazygit, "lazygit");
        let partial = parse(&format!(
            "roots = [\"{}\"]\n[commands]\nopen = \"fish\"\n",
            dir.display()
        ))
        .expect("valid config");
        assert_eq!(partial.commands.hunk, "hunk diff");
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn parse_rejects_config_without_roots() {
        assert!(parse("[commands]\nhunk = \"hunk\"\n").is_err());
    }

    #[test]
    fn shell_quote_wraps_paths_with_spaces_and_quotes() {
        assert_eq!(shell_quote("/a b/proj"), "'/a b/proj'");
        assert_eq!(shell_quote("/a/it's"), "'/a/it'\\''s'");
    }

    #[test]
    fn program_checks_skip_leading_env_assignments() {
        let command = "GTK_MODULES= GTK_USE_PORTAL=1 /bin/sh";
        assert!(program_available(command));
        assert_eq!(command_program(command), "/bin/sh");
    }

    #[test]
    fn expand_replaces_home_and_env_vars() {
        assert_eq!(expand("~/c"), format!("{}/c", env::var("HOME").unwrap()));
        assert_eq!(expand("$SHELL"), env::var("SHELL").unwrap_or_default());
        assert_eq!(expand("${GP_UNSET_VAR}/b"), "/b");
    }
}
