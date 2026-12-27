//! URL / path / email hit testing for terminal panes.
//! Rules follow the Electron `termLinks` / `termContext` helpers.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HitKind {
    Url,
    Email,
    Path,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContextHit {
    pub kind: HitKind,
    pub text: String,
}

/// Strip trailing punctuation commonly glued to paths/URLs in output.
pub fn trim_trail(s: &str) -> String {
    s.trim_end_matches(['.', ',', ';', ':', '!', '?', ')'])
        .to_string()
}

pub fn classify_text(raw: &str) -> Option<ContextHit> {
    let text = trim_trail(raw.trim());
    if text.is_empty() {
        return None;
    }
    let lower = text.to_ascii_lowercase();
    if lower.starts_with("https://") || lower.starts_with("http://") {
        return Some(ContextHit {
            kind: HitKind::Url,
            text,
        });
    }
    if lower.starts_with("mailto:") || is_email(&text) {
        let mail = if lower.starts_with("mailto:") {
            text
        } else {
            format!("mailto:{text}")
        };
        return Some(ContextHit {
            kind: HitKind::Email,
            text: mail,
        });
    }
    if lower.starts_with("file://")
        || is_windows_drive(&text)
        || text.starts_with(r"\\")
        || is_unix_abs(&text)
    {
        return Some(ContextHit {
            kind: HitKind::Path,
            text,
        });
    }
    None
}

fn is_email(text: &str) -> bool {
    let Some((user, host)) = text.split_once('@') else {
        return false;
    };
    !user.is_empty()
        && !host.is_empty()
        && host.contains('.')
        && !text.contains(char::is_whitespace)
        && user
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '%' | '+' | '-'))
        && host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-'))
}

fn is_windows_drive(text: &str) -> bool {
    let b = text.as_bytes();
    b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/')
}

fn is_unix_abs(text: &str) -> bool {
    let mut parts = text.split('/');
    if parts.next() != Some("") {
        return false;
    }
    parts.filter(|p| !p.is_empty()).count() >= 1 && text.len() > 1
}

fn is_url_char(c: char) -> bool {
    !c.is_whitespace() && !matches!(c, '"' | '\'' | '<' | '>')
}

fn is_win_path_char(c: char) -> bool {
    !c.is_whitespace() && !matches!(c, '"' | '\'' | '<' | '>' | '|' | '*' | '?')
}

fn is_unix_path_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '/')
}

fn col_to_char_index(text: &str, col: usize) -> Option<usize> {
    let n = text.chars().count();
    if n == 0 {
        return None;
    }
    Some(col.min(n - 1))
}

fn match_span<F>(text: &str, col: usize, mut take: F) -> Option<(usize, usize)>
where
    F: FnMut(&[char], usize) -> Option<usize>,
{
    let chars: Vec<char> = text.chars().collect();
    let idx = col_to_char_index(text, col)?;
    let mut i = 0;
    while i < chars.len() {
        if let Some(len) = take(&chars, i) {
            let cleaned = trim_trail(&chars[i..i + len].iter().collect::<String>());
            let end = i + cleaned.chars().count();
            if cleaned.chars().count() >= 2 && idx >= i && idx < end {
                return Some((i, end));
            }
            i += len.max(1);
            continue;
        }
        i += 1;
    }
    None
}

fn take_prefixed(chars: &[char], i: usize, prefix: &str, ok: fn(char) -> bool) -> Option<usize> {
    let rest: String = chars[i..].iter().collect();
    if !rest
        .to_ascii_lowercase()
        .starts_with(&prefix.to_ascii_lowercase())
    {
        return None;
    }
    let mut len = prefix.chars().count();
    while i + len < chars.len() && ok(chars[i + len]) {
        len += 1;
    }
    if len > prefix.chars().count() {
        Some(len)
    } else {
        None
    }
}

fn take_http(chars: &[char], i: usize) -> Option<usize> {
    take_prefixed(chars, i, "https://", is_url_char)
        .or_else(|| take_prefixed(chars, i, "http://", is_url_char))
}

fn take_mailto(chars: &[char], i: usize) -> Option<usize> {
    take_prefixed(chars, i, "mailto:", is_url_char)
}

fn take_file_uri(chars: &[char], i: usize) -> Option<usize> {
    take_prefixed(chars, i, "file://", is_url_char)
}

fn take_email(chars: &[char], i: usize) -> Option<usize> {
    if i > 0 {
        let prev = chars[i - 1];
        if prev.is_ascii_alphanumeric() || matches!(prev, '.' | '_' | '%' | '+' | '-') {
            return None;
        }
    }
    let mut at = None;
    let mut j = i;
    while j < chars.len() {
        let c = chars[j];
        if c == '@' {
            at = Some(j);
            j += 1;
            break;
        }
        if !(c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '%' | '+' | '-')) {
            return None;
        }
        j += 1;
    }
    let at = at?;
    if at == i {
        return None;
    }
    let host_start = j;
    while j < chars.len() {
        let c = chars[j];
        if !(c.is_ascii_alphanumeric() || matches!(c, '.' | '-')) {
            break;
        }
        j += 1;
    }
    if j == host_start {
        return None;
    }
    let text: String = chars[i..j].iter().collect();
    if is_email(&trim_trail(&text)) {
        Some(j - i)
    } else {
        None
    }
}

fn take_win_path(chars: &[char], i: usize) -> Option<usize> {
    let drive = chars.get(i).is_some_and(|c| c.is_ascii_alphabetic())
        && chars.get(i + 1) == Some(&':')
        && matches!(chars.get(i + 2), Some('\\' | '/'));
    let unc = chars.get(i) == Some(&'\\') && chars.get(i + 1) == Some(&'\\');
    if !drive && !unc {
        return None;
    }
    let mut len = if drive { 3 } else { 2 };
    while i + len < chars.len() && is_win_path_char(chars[i + len]) {
        len += 1;
    }
    if len > if drive { 3 } else { 2 } {
        Some(len)
    } else {
        None
    }
}

fn take_unix_path(chars: &[char], i: usize) -> Option<usize> {
    if chars[i] != '/' {
        return None;
    }
    if i > 0 && is_unix_path_char(chars[i - 1]) {
        return None;
    }
    let mut len = 1;
    let mut segments = 0;
    let mut in_seg = false;
    while i + len < chars.len() && is_unix_path_char(chars[i + len]) {
        if chars[i + len] == '/' {
            if in_seg {
                segments += 1;
                in_seg = false;
            }
        } else {
            in_seg = true;
        }
        len += 1;
    }
    if in_seg {
        segments += 1;
    }
    if segments >= 2 { Some(len) } else { None }
}

fn hit_from_span(text: &str, start: usize, end: usize) -> Option<ContextHit> {
    let slice: String = text.chars().skip(start).take(end - start).collect();
    classify_text(&slice)
}

/// Hit under a 0-based column. Prefers URL, then email, file URI, Windows path, Unix path.
pub fn hit_at_col(line: &str, col: usize) -> Option<ContextHit> {
    if let Some((a, b)) = match_span(line, col, take_http) {
        return hit_from_span(line, a, b);
    }
    if let Some((a, b)) = match_span(line, col, take_mailto) {
        return hit_from_span(line, a, b);
    }
    if let Some((a, b)) = match_span(line, col, take_email) {
        return hit_from_span(line, a, b);
    }
    if let Some((a, b)) = match_span(line, col, take_file_uri) {
        return hit_from_span(line, a, b);
    }
    if let Some((a, b)) = match_span(line, col, take_win_path) {
        return hit_from_span(line, a, b);
    }
    if let Some((a, b)) = match_span(line, col, take_unix_path) {
        return hit_from_span(line, a, b);
    }
    None
}

/// Prefer a classifiable selection; otherwise the token under the click.
pub fn resolve_context_hit(line: &str, col: usize, selection: Option<&str>) -> Option<ContextHit> {
    if let Some(sel) = selection
        && let Some(hit) = classify_text(sel)
    {
        return Some(hit);
    }
    hit_at_col(line, col)
}

pub fn path_for_open(raw: &str) -> String {
    let t = trim_trail(raw.trim());
    if t.to_ascii_lowercase().starts_with("file://") {
        return file_uri_to_path(&t).unwrap_or(t);
    }
    t
}

fn file_uri_to_path(uri: &str) -> Option<String> {
    let rest = uri.get(7..)?;
    let decoded = percent_decode(rest);
    let path = decoded.strip_prefix("localhost").unwrap_or(&decoded);
    let path = path.strip_prefix('/').unwrap_or(path);
    if path.len() >= 2 && path.as_bytes()[0].is_ascii_alphabetic() && path.as_bytes()[1] == b':' {
        return Some(path.replace('/', "\\"));
    }
    if uri.to_ascii_lowercase().starts_with("file:///") {
        if cfg!(windows) && path.len() >= 2 && path.as_bytes()[1] == b':' {
            return Some(path.replace('/', "\\"));
        }
        return Some(format!("/{path}"));
    }
    Some(decoded)
}

fn percent_decode(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(h), Some(l)) = (
                (bytes[i + 1] as char).to_digit(16),
                (bytes[i + 2] as char).to_digit(16),
            )
        {
            out.push(((h << 4) | l) as u8);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub fn open_label(kind: HitKind) -> &'static str {
    match kind {
        HitKind::Url => "Open link",
        HitKind::Email => "Open email",
        HitKind::Path => "Open path",
    }
}

pub fn copy_label(kind: HitKind) -> &'static str {
    match kind {
        HitKind::Url => "Copy link",
        HitKind::Email => "Copy email",
        HitKind::Path => "Copy path",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_http_url_and_trims_period() {
        let hit = hit_at_col("see https://example.com/foo.", 10).unwrap();
        assert_eq!(hit.kind, HitKind::Url);
        assert_eq!(hit.text, "https://example.com/foo");
    }

    #[test]
    fn finds_windows_and_unix_paths() {
        let win = hit_at_col(r"open D:\repos\app\src now", 8).unwrap();
        assert_eq!(win.kind, HitKind::Path);
        assert_eq!(win.text, r"D:\repos\app\src");
        let unix = hit_at_col("cd /home/me/src", 5).unwrap();
        assert_eq!(unix.text, "/home/me/src");
    }

    #[test]
    fn ignores_plain_prompt_text() {
        assert!(hit_at_col("hello world", 1).is_none());
        assert!(hit_at_col("git status", 2).is_none());
    }

    #[test]
    fn classify_email_adds_mailto() {
        let hit = classify_text("dev@example.com").unwrap();
        assert_eq!(hit.kind, HitKind::Email);
        assert_eq!(hit.text, "mailto:dev@example.com");
    }

    #[test]
    fn selection_wins_over_click_token() {
        let hit = resolve_context_hit("plain", 0, Some("https://example.com")).unwrap();
        assert_eq!(hit.kind, HitKind::Url);
    }

    #[test]
    fn file_uri_strips_windows_slash() {
        assert_eq!(
            path_for_open("file:///C:/Users/me/a.txt"),
            r"C:\Users\me\a.txt"
        );
    }
}
