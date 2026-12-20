//! Hyprland Lua keybind parsing/editing for Settings.
//! Works directly on `~/.config/hypr/source-configs/keybinds.lua`: each `hl.bind(...)` call
//! exposes the byte span of its shortcut expression and, for `exec_cmd`, its string literal.

use std::path::PathBuf;

#[derive(Clone, Debug)]
pub struct Bind {
    pub file: PathBuf,
    key_span: (usize, usize),
    cmd_span: Option<(usize, usize)>,
    pub key: String,
    pub action: String,
    pub command: Option<String>,
}

fn home() -> String {
    std::env::var("HOME").unwrap_or_default()
}

pub fn path() -> PathBuf {
    PathBuf::from(format!(
        "{}/.config/hypr/source-configs/keybinds.lua",
        home()
    ))
}

pub fn load() -> Vec<Bind> {
    let p = path();
    let Ok(text) = std::fs::read_to_string(&p) else {
        return Vec::new();
    };
    parse(&text, &p)
}

fn decode_lua_string(s: &str) -> Option<(String, usize, usize)> {
    let bytes = s.as_bytes();
    let quote = *bytes.first()?;
    if quote != b'"' && quote != b'\'' {
        return None;
    }
    let mut out = String::new();
    let mut i = 1usize;
    let mut end = None;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'\\' && i + 1 < bytes.len() {
            let n = bytes[i + 1];
            match n {
                b'n' => out.push('\n'),
                b't' => out.push('\t'),
                b'r' => out.push('\r'),
                b'\\' => out.push('\\'),
                b'"' => out.push('"'),
                b'\'' => out.push('\''),
                other => out.push(other as char),
            }
            i += 2;
            continue;
        }
        if b == quote {
            end = Some(i + 1);
            break;
        }
        let ch = s[i..].chars().next()?;
        out.push(ch);
        i += ch.len_utf8();
    }
    let end = end?;
    Some((out, 0, end))
}

fn parse_key_expr(expr: &str) -> String {
    let bytes = expr.as_bytes();
    let mut out = String::new();
    let mut i = 0usize;
    while i < bytes.len() {
        let rest = &expr[i..];
        if rest.starts_with("mainMod") {
            out.push_str("SUPER");
            i += "mainMod".len();
        } else if bytes[i] == b'"' || bytes[i] == b'\'' {
            if let Some((s, _, len)) = decode_lua_string(rest) {
                out.push_str(&s);
                i += len;
            } else {
                i += 1;
            }
        } else {
            let ch = rest.chars().next().unwrap();
            i += ch.len_utf8();
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn lua_escape(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            _ => out.push(c),
        }
    }
    out
}

/// Split the top-level arguments of a Lua call starting right after `(`.
/// Returns argument spans (trimmed) and the byte offset after the closing `)`.
fn split_args(text: &str, open: usize) -> Option<(Vec<(usize, usize)>, usize)> {
    let bytes = text.as_bytes();
    let mut args: Vec<(usize, usize)> = Vec::new();
    let mut i = open;
    let mut paren = 1i32;
    let mut brace = 0i32;
    let mut bracket = 0i32;
    let mut arg_start = open;
    let mut quote: Option<u8> = None;
    let mut escape = false;
    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = quote {
            if escape {
                escape = false;
            } else if b == b'\\' {
                escape = true;
            } else if b == q {
                quote = None;
            }
            i += 1;
            continue;
        }
        match b {
            b'"' | b'\'' => quote = Some(b),
            b'(' => paren += 1,
            b')' => {
                paren -= 1;
                if paren == 0 {
                    let span = trim_span(text, arg_start, i);
                    if span.0 < span.1 {
                        args.push(span);
                    }
                    return Some((args, i + 1));
                }
            }
            b'{' => brace += 1,
            b'}' => brace -= 1,
            b'[' => bracket += 1,
            b']' => bracket -= 1,
            b',' if paren == 1 && brace == 0 && bracket == 0 => {
                let span = trim_span(text, arg_start, i);
                args.push(span);
                arg_start = i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    None
}

fn trim_span(text: &str, mut a: usize, mut b: usize) -> (usize, usize) {
    let bytes = text.as_bytes();
    while a < b && bytes[a].is_ascii_whitespace() {
        a += 1;
    }
    while b > a && bytes[b - 1].is_ascii_whitespace() {
        b -= 1;
    }
    (a, b)
}

/// Find `hl.dsp.exec_cmd("<command>")` inside the action span and return the command and the
/// absolute span of its quoted string literal.
fn parse_exec_cmd(text: &str, action: (usize, usize)) -> Option<(String, (usize, usize))> {
    let s = &text[action.0..action.1];
    let rel = s.find("exec_cmd")?;
    let after = action.0 + rel + "exec_cmd".len();
    let rest = &text[after..action.1];
    let mut off = 0usize;
    while off < rest.len() && rest.as_bytes()[off].is_ascii_whitespace() {
        off += 1;
    }
    if rest.as_bytes().get(off) != Some(&b'(') {
        return None;
    }
    off += 1;
    while off < rest.len() && rest.as_bytes()[off].is_ascii_whitespace() {
        off += 1;
    }
    let start = after + off;
    let tail = &text[start..action.1];
    if tail.starts_with('"') || tail.starts_with('\'') {
        let (cmd, _, len) = decode_lua_string(tail)?;
        Some((cmd, (start, start + len)))
    } else {
        // Variable / identifier argument such as `terminal`: show it, and let an edit replace
        // the whole argument with a literal command string.
        let mut end = 0usize;
        while end < tail.len() {
            let c = tail[end..].chars().next()?;
            if c == ')' || c == ',' || c.is_whitespace() {
                break;
            }
            end += c.len_utf8();
        }
        let arg = tail[..end].trim();
        if arg.is_empty() {
            return None;
        }
        Some((arg.to_string(), (start, start + arg.len())))
    }
}

fn parse(text: &str, file: &PathBuf) -> Vec<Bind> {
    let bytes = text.as_bytes();
    let needle = b"hl.bind(";
    let mut out = Vec::new();
    let mut pos = 0usize;
    while pos + needle.len() <= bytes.len() {
        let Some(rel) = text[pos..].find("hl.bind(") else {
            break;
        };
        let at = pos + rel;
        let line_start = text[..at].rfind('\n').map(|i| i + 1).unwrap_or(0);
        let prefix = text[line_start..at].trim_start();
        if prefix.starts_with("--") {
            pos = at + needle.len();
            continue;
        }
        let open = at + needle.len();
        let Some((args, next)) = split_args(text, open) else {
            pos = at + needle.len();
            continue;
        };
        pos = next;
        let (Some(key_arg), Some(action_arg)) = (args.first(), args.get(1)) else {
            continue;
        };
        let key = parse_key_expr(&text[key_arg.0..key_arg.1]);
        if key.is_empty() {
            continue;
        }
        let raw_action = text[action_arg.0..action_arg.1].trim().to_string();
        let (command, cmd_span) = match parse_exec_cmd(text, *action_arg) {
            Some((cmd, span)) => (Some(cmd.clone()), Some(span)),
            None => (None, None),
        };
        let action = if command.is_some() {
            command.clone().unwrap_or_default()
        } else {
            raw_action
                .strip_prefix("hl.dsp.")
                .unwrap_or(&raw_action)
                .to_string()
        };
        out.push(Bind {
            file: file.clone(),
            key_span: *key_arg,
            cmd_span,
            key,
            action,
            command,
        });
    }
    out
}

fn key_expr_for(combo: &str) -> String {
    let parts: Vec<&str> = combo
        .split('+')
        .map(|p| p.trim())
        .filter(|p| !p.is_empty())
        .collect();
    if let Some(rest) = parts.strip_prefix(&["SUPER"]) {
        format!(
            "mainMod .. \" + {}\"",
            lua_escape(&rest.join(" + "))
        )
    } else {
        format!("\"{}\"", lua_escape(combo))
    }
}

fn replace_span(bind: &Bind, span: (usize, usize), replacement: &str) -> Result<(), String> {
    let mut text = std::fs::read_to_string(&bind.file).map_err(|e| e.to_string())?;
    if span.1 > text.len() || span.0 > span.1 {
        return Err("keybind span out of date".into());
    }
    text.replace_range(span.0..span.1, replacement);
    std::fs::write(&bind.file, text).map_err(|e| e.to_string())?;
    Ok(())
}

/// Rewrite the shortcut expression of `bind` to `combo` (e.g. "SUPER + SHIFT + Q") and reload.
pub fn set_key(bind: &Bind, combo: &str) -> Result<(), String> {
    let combo = combo.trim();
    if combo.is_empty() {
        return Err("empty shortcut".into());
    }
    replace_span(bind, bind.key_span, &key_expr_for(combo))?;
    crate::hypr::reload();
    Ok(())
}

/// Rewrite the command string of an `exec_cmd` bind and reload.
pub fn set_command(bind: &Bind, cmd: &str) -> Result<(), String> {
    let Some(span) = bind.cmd_span else {
        return Err("not a command bind".into());
    };
    let replacement = format!("\"{}\"", lua_escape(cmd.trim()));
    replace_span(bind, span, &replacement)?;
    crate::hypr::reload();
    Ok(())
}

fn append_bind(text: &str, combo: &str, cmd: &str) -> String {
    let mut out = text.to_string();
    if out.is_empty() {
        out.push_str("local mainMod = \"SUPER\"\n\n");
    } else if !out.ends_with('\n') {
        out.push('\n');
    }
    out.push_str(&format!(
        "hl.bind({}, hl.dsp.exec_cmd(\"{}\"))\n",
        key_expr_for(combo),
        lua_escape(cmd.trim())
    ));
    out
}

/// Append a new exec_cmd bind to keybinds.lua and reload Hyprland.
pub fn add(combo: &str, cmd: &str) -> Result<(), String> {
    let combo = combo.trim();
    let cmd = cmd.trim();
    if combo.is_empty() || cmd.is_empty() {
        return Err("shortcut and command are required".into());
    }
    let p = path();
    let text = std::fs::read_to_string(&p).unwrap_or_default();
    let out = append_bind(&text, combo, cmd);
    std::fs::write(&p, out).map_err(|e| e.to_string())?;
    crate::hypr::reload();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"
local mainMod = "SUPER"
hl.bind(mainMod .. " + Q", hl.dsp.window.close())
hl.bind(mainMod .. " + SHIFT + Q", hl.dsp.exec_cmd("echo \"hi\" && run")) hl.bind(mainMod .. " + Period", hl.dsp.exec_cmd("emoji"))
hl.bind("ALT + L", hl.dsp.exec_cmd("hyprlock"))
-- hl.bind("SUPER + X", hl.dsp.exec_cmd("commented"))
"#;

    #[test]
    fn parses_binds_keys_commands_and_spans() {
        let p = PathBuf::from("/tmp/keybinds-test");
        let binds = parse(SAMPLE, &p);
        assert_eq!(binds.len(), 4);
        assert_eq!(binds[0].key, "SUPER + Q");
        assert_eq!(binds[0].action, "window.close()");
        assert_eq!(binds[1].key, "SUPER + SHIFT + Q");
        assert_eq!(binds[1].command.as_deref(), Some("echo \"hi\" && run"));
        assert_eq!(binds[2].key, "SUPER + Period");
        assert_eq!(binds[2].command.as_deref(), Some("emoji"));
        assert_eq!(binds[3].key, "ALT + L");
        assert_eq!(binds[3].command.as_deref(), Some("hyprlock"));
    }

    #[test]
    fn key_expr_uses_main_mod_for_super() {
        assert_eq!(key_expr_for("SUPER + SHIFT + Q"), "mainMod .. \" + SHIFT + Q\"");
        assert_eq!(key_expr_for("CTRL + ALT + A"), "\"CTRL + ALT + A\"");
    }

    #[test]
    fn appends_new_bind() {
        let text = append_bind(SAMPLE, "SUPER + CTRL + S", "~/bin/script.sh");
        let binds = parse(&text, &PathBuf::from("/tmp/x"));
        assert_eq!(binds.len(), 5);
        let last = binds.last().unwrap();
        assert_eq!(last.key, "SUPER + CTRL + S");
        assert_eq!(last.command.as_deref(), Some("~/bin/script.sh"));
        let empty = append_bind("", "ALT + F9", "run-it");
        assert!(empty.contains("local mainMod"));
        assert_eq!(parse(&empty, &PathBuf::from("/tmp/x"))[0].key, "ALT + F9");
    }

    #[test]
    fn edits_only_the_selected_bind() {
        let p = std::env::temp_dir().join(format!("island-keybinds-{}", std::process::id()));
        std::fs::write(&p, SAMPLE).unwrap();
        let binds = parse(SAMPLE, &p);
        // replace span helper without hypr reload
        replace_span(&binds[1], binds[1].key_span, &key_expr_for("SUPER + SHIFT + W")).unwrap();
        replace_span(&binds[1], binds[1].cmd_span.unwrap(), "\"new cmd\"").unwrap();
        let text = std::fs::read_to_string(&p).unwrap();
        let again = parse(&text, &p);
        assert_eq!(again[0].key, "SUPER + Q");
        assert_eq!(again[1].key, "SUPER + SHIFT + W");
        assert_eq!(again[1].command.as_deref(), Some("new cmd"));
        assert_eq!(again[2].key, "SUPER + Period");
        assert_eq!(again[3].key, "ALT + L");
        let _ = std::fs::remove_file(&p);
    }
}


