//! A small Markdown renderer for the help texts and the updater's changelog
//! (the original uses `react-markdown` with `remark-gfm` and `rehype-raw`).
//!
//! The output is inserted with `inner_html`, so it is safe by construction:
//! every character of the input is escaped unless it is recognised markup,
//! and markup is always re-emitted from a fixed set of tags and attributes.
//! Raw HTML in the input is not passed through; only `<br>`, a few inline
//! formatting tags without attributes and `<a href="...">` (with a checked
//! URL) are understood, everything else is shown as text.
//!
//! Supported: headings, paragraphs, hard breaks, emphasis, strikethrough,
//! code spans, fenced code, block quotes, bullet and numbered lists (nested),
//! tables, horizontal rules, links, images, bare and `<...>` URLs.
//! Links to other sites open in a new tab.

/// Nesting of quotes and lists beyond this is shown as plain text.
const MAX_DEPTH: usize = 8;

/// Inline tags that may be written as raw HTML (without attributes).
const INLINE_TAGS: &[&str] = &[
    "b", "i", "em", "strong", "code", "kbd", "sub", "sup", "u", "s", "del",
];

/// Renders Markdown to HTML that is safe to insert into the page.
pub fn to_html(markdown: &str) -> String {
    let lines: Vec<&str> = markdown.lines().collect();
    let mut out = String::new();
    blocks(&lines, &mut out, 0, false);
    out
}

/// Escapes text for use in HTML content and in double-quoted attributes.
pub fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        push_escaped(&mut out, c);
    }
    out
}

fn push_escaped(out: &mut String, c: char) {
    match c {
        '&' => out.push_str("&amp;"),
        '<' => out.push_str("&lt;"),
        '>' => out.push_str("&gt;"),
        '"' => out.push_str("&quot;"),
        '\'' => out.push_str("&#39;"),
        _ => out.push(c),
    }
}

/// Whether a link target may be used: `http`, `https` and `mailto` URLs and
/// anything without a scheme (relative paths, fragments).
pub fn is_safe_url(url: &str) -> bool {
    // Browsers ignore whitespace and control characters inside the scheme.
    let compact: String = url
        .chars()
        .filter(|c| !c.is_whitespace() && !c.is_control())
        .collect::<String>()
        .to_ascii_lowercase();
    if compact.is_empty() {
        return false;
    }
    let scheme_end = compact.find(':');
    let path_start = compact.find(['/', '?', '#']);
    match (scheme_end, path_start) {
        (Some(colon), Some(path)) if path < colon => true,
        (Some(colon), _) => matches!(&compact[..colon], "http" | "https" | "mailto"),
        (None, _) => true,
    }
}

fn is_external(url: &str) -> bool {
    let lower = url.trim_start().to_ascii_lowercase();
    lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("//")
}

fn open_link(out: &mut String, url: &str) {
    out.push_str("<a href=\"");
    out.push_str(&escape(url.trim()));
    out.push('"');
    if is_external(url) {
        out.push_str(" target=\"_blank\" rel=\"noopener noreferrer\"");
    }
    out.push('>');
}

// --- blocks -----------------------------------------------------------------

fn indent_of(line: &str) -> usize {
    line.chars()
        .take_while(|c| *c == ' ' || *c == '\t')
        .map(|c| if c == '\t' { 4 } else { 1 })
        .sum()
}

fn strip_indent(line: &str, columns: usize) -> &str {
    let mut seen = 0;
    for (i, c) in line.char_indices() {
        if seen >= columns || (c != ' ' && c != '\t') {
            return &line[i..];
        }
        seen += if c == '\t' { 4 } else { 1 };
    }
    ""
}

fn fence(line: &str) -> Option<&'static str> {
    let t = line.trim_start();
    if t.starts_with("```") {
        Some("```")
    } else if t.starts_with("~~~") {
        Some("~~~")
    } else {
        None
    }
}

fn heading(line: &str) -> Option<(usize, &str)> {
    let t = line.trim_start();
    let level = t.chars().take_while(|c| *c == '#').count();
    if !(1..=6).contains(&level) {
        return None;
    }
    let rest = &t[level..];
    if !rest.is_empty() && !rest.starts_with([' ', '\t']) {
        return None;
    }
    Some((level, rest.trim().trim_end_matches('#').trim_end()))
}

fn is_rule(line: &str) -> bool {
    let t: Vec<char> = line.chars().filter(|c| !c.is_whitespace()).collect();
    t.len() >= 3 && matches!(t[0], '-' | '*' | '_') && t.iter().all(|c| *c == t[0])
}

struct Marker {
    indent: usize,
    ordered: bool,
    start: u32,
    /// Column where the item's text starts.
    content: usize,
    /// Byte offset of the item's text in its line.
    text_at: usize,
}

fn list_marker(line: &str) -> Option<Marker> {
    let indent = indent_of(line);
    let t = line.trim_start();
    let mut chars = t.chars();
    let first = chars.next()?;
    if matches!(first, '-' | '*' | '+') {
        let rest = &t[1..];
        if rest.is_empty() || rest.starts_with([' ', '\t']) {
            return Some(Marker {
                indent,
                ordered: false,
                start: 1,
                content: indent + 2,
                text_at: line.len() - rest.len() + usize::from(!rest.is_empty()),
            });
        }
        return None;
    }
    let digits = t.chars().take_while(char::is_ascii_digit).count();
    if digits == 0 || digits > 9 {
        return None;
    }
    let rest = &t[digits..];
    if !rest.starts_with(['.', ')']) {
        return None;
    }
    let after = &rest[1..];
    if !(after.is_empty() || after.starts_with([' ', '\t'])) {
        return None;
    }
    Some(Marker {
        indent,
        ordered: true,
        start: t[..digits].parse().unwrap_or(1),
        content: indent + digits + 2,
        text_at: line.len() - after.len() + usize::from(!after.is_empty()),
    })
}

fn table_cells(line: &str) -> Vec<String> {
    let t = line.trim();
    let t = t.strip_prefix('|').unwrap_or(t);
    let mut cells = Vec::new();
    let mut current = String::new();
    let mut chars = t.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' if chars.peek() == Some(&'|') => {
                current.push('|');
                chars.next();
            }
            '|' => cells.push(std::mem::take(&mut current)),
            _ => current.push(c),
        }
    }
    if !current.trim().is_empty() {
        cells.push(current);
    }
    cells.into_iter().map(|c| c.trim().to_owned()).collect()
}

fn is_table_delimiter(line: &str) -> bool {
    if !line.contains('-') || !line.contains('|') {
        return false;
    }
    let cells = table_cells(line);
    !cells.is_empty()
        && cells.iter().all(|c| {
            let inner = c.trim_matches(':');
            !inner.is_empty() && inner.chars().all(|ch| ch == '-')
        })
}

/// Whether a line begins something other than paragraph text.
fn starts_block(line: &str) -> bool {
    fence(line).is_some()
        || heading(line).is_some()
        || is_rule(line)
        || line.trim_start().starts_with('>')
        || list_marker(line).is_some()
}

fn blocks(lines: &[&str], out: &mut String, depth: usize, tight: bool) {
    if depth > MAX_DEPTH {
        out.push_str("<p>");
        out.push_str(&escape(&lines.join("\n")));
        out.push_str("</p>\n");
        return;
    }
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        if line.trim().is_empty() {
            i += 1;
        } else if let Some(mark) = fence(line) {
            i += 1;
            out.push_str("<pre><code>");
            while i < lines.len() && !lines[i].trim_start().starts_with(mark) {
                out.push_str(&escape(lines[i]));
                out.push('\n');
                i += 1;
            }
            out.push_str("</code></pre>\n");
            i += 1;
        } else if let Some((level, text)) = heading(line) {
            out.push_str(&format!("<h{level}>"));
            inline(text, out);
            out.push_str(&format!("</h{level}>\n"));
            i += 1;
        } else if is_rule(line) {
            out.push_str("<hr>\n");
            i += 1;
        } else if line.trim_start().starts_with('>') {
            let mut quoted = Vec::new();
            while i < lines.len() && lines[i].trim_start().starts_with('>') {
                let rest = &lines[i].trim_start()[1..];
                quoted.push(rest.strip_prefix(' ').unwrap_or(rest));
                i += 1;
            }
            out.push_str("<blockquote>\n");
            blocks(&quoted, out, depth + 1, false);
            out.push_str("</blockquote>\n");
        } else if let Some(marker) = list_marker(line) {
            i = list(lines, i, &marker, out, depth);
        } else if line.contains('|') && lines.get(i + 1).is_some_and(|l| is_table_delimiter(l)) {
            i = table(lines, i, out);
        } else {
            let start = i;
            i += 1;
            while i < lines.len() && !lines[i].trim().is_empty() && !starts_block(lines[i]) {
                i += 1;
            }
            let text = lines[start..i]
                .iter()
                .map(|l| l.trim_start())
                .collect::<Vec<_>>()
                .join("\n");
            if !tight {
                out.push_str("<p>");
            }
            inline(text.trim_end(), out);
            out.push_str(if tight { "\n" } else { "</p>\n" });
        }
    }
}

/// Renders the list starting at `lines[i]`; returns the index after it.
fn list(lines: &[&str], mut i: usize, first: &Marker, out: &mut String, depth: usize) -> usize {
    let mut items: Vec<Vec<&str>> = Vec::new();
    let mut loose = false;
    let mut content = first.content;
    while i < lines.len() {
        let line = lines[i];
        if line.trim().is_empty() {
            // A blank line ends the list unless the list goes on after it.
            let next = lines[i + 1..].iter().find(|l| !l.trim().is_empty());
            let continues = next.is_some_and(|n| {
                indent_of(n) >= content
                    || list_marker(n)
                        .is_some_and(|m| m.indent == first.indent && m.ordered == first.ordered)
            });
            if !continues {
                break;
            }
            loose = true;
            if let Some(item) = items.last_mut() {
                item.push("");
            }
            i += 1;
            continue;
        }
        let marker = list_marker(line);
        match marker {
            Some(m) if m.indent == first.indent && m.ordered == first.ordered && !is_rule(line) => {
                content = m.content;
                items.push(vec![&line[m.text_at..]]);
            }
            _ if indent_of(line) > first.indent && !items.is_empty() => {
                if let Some(item) = items.last_mut() {
                    item.push(strip_indent(line, content));
                }
            }
            // Text right below an item belongs to it ("lazy continuation").
            None if !starts_block(line)
                && items.last().is_some_and(|it| it.last() != Some(&"")) =>
            {
                if let Some(item) = items.last_mut() {
                    item.push(line.trim_start());
                }
            }
            _ => break,
        }
        i += 1;
    }
    if first.ordered {
        if first.start == 1 {
            out.push_str("<ol>\n");
        } else {
            out.push_str(&format!("<ol start=\"{}\">\n", first.start));
        }
    } else {
        out.push_str("<ul>\n");
    }
    for item in &items {
        out.push_str("<li>");
        blocks(item, out, depth + 1, !loose);
        // Tight items end with a newline that is of no use before `</li>`.
        if out.ends_with('\n') {
            out.pop();
        }
        out.push_str("</li>\n");
    }
    out.push_str(if first.ordered { "</ol>\n" } else { "</ul>\n" });
    i
}

/// Renders the table whose header is `lines[i]`; returns the index after it.
fn table(lines: &[&str], mut i: usize, out: &mut String) -> usize {
    let header = table_cells(lines[i]);
    let columns = header.len();
    i += 2;
    out.push_str("<table>\n<thead><tr>");
    for cell in &header {
        out.push_str("<th>");
        inline(cell, out);
        out.push_str("</th>");
    }
    out.push_str("</tr></thead>\n<tbody>\n");
    while i < lines.len() && !lines[i].trim().is_empty() && lines[i].contains('|') {
        let cells = table_cells(lines[i]);
        out.push_str("<tr>");
        for column in 0..columns {
            out.push_str("<td>");
            if let Some(cell) = cells.get(column) {
                inline(cell, out);
            }
            out.push_str("</td>");
        }
        out.push_str("</tr>\n");
        i += 1;
    }
    out.push_str("</tbody>\n</table>\n");
    i
}

// --- inline -----------------------------------------------------------------

fn inline(text: &str, out: &mut String) {
    let chars: Vec<char> = text.chars().collect();
    inline_chars(&chars, out, 0);
}

fn starts_with(chars: &[char], at: usize, needle: &str) -> bool {
    let mut rest = chars.get(at..).unwrap_or(&[]).iter();
    needle.chars().all(|n| rest.next() == Some(&n))
}

fn starts_with_ignore_case(chars: &[char], at: usize, needle: &str) -> bool {
    let mut rest = chars.get(at..).unwrap_or(&[]).iter();
    needle
        .chars()
        .all(|n| rest.next().map(char::to_ascii_lowercase) == Some(n))
}

fn find(chars: &[char], from: usize, needle: &str) -> Option<usize> {
    (from..chars.len()).find(|i| starts_with(chars, *i, needle))
}

fn text_of(chars: &[char]) -> String {
    chars.iter().collect()
}

fn inline_chars(chars: &[char], out: &mut String, depth: usize) {
    if depth > MAX_DEPTH {
        out.push_str(&escape(&text_of(chars)));
        return;
    }
    // Raw inline tags that were opened here and still need closing.
    let mut open_tags: Vec<&'static str> = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let consumed = match c {
            '\\' => backslash(chars, i, out),
            '`' => code_span(chars, i, out),
            '!' if chars.get(i + 1) == Some(&'[') => link(chars, i + 1, out, depth, true),
            '[' => link(chars, i, out, depth, false),
            '<' => angle(chars, i, out, &mut open_tags),
            '*' | '_' | '~' => emphasis(chars, i, out, depth),
            '&' => entity(chars, i, out),
            'h' | 'H' => bare_url(chars, i, out),
            '\n' => {
                // Two spaces before a line end make a hard break.
                if i >= 2 && chars[i - 1] == ' ' && chars[i - 2] == ' ' {
                    while out.ends_with(' ') {
                        out.pop();
                    }
                    out.push_str("<br>");
                }
                out.push('\n');
                Some(i + 1)
            }
            _ => None,
        };
        match consumed {
            Some(next) => i = next,
            None => {
                push_escaped(out, c);
                i += 1;
            }
        }
    }
    while let Some(tag) = open_tags.pop() {
        out.push_str(&format!("</{tag}>"));
    }
}

fn backslash(chars: &[char], i: usize, out: &mut String) -> Option<usize> {
    match chars.get(i + 1) {
        Some('\n') => {
            out.push_str("<br>\n");
            Some(i + 2)
        }
        Some(c) if c.is_ascii_punctuation() => {
            push_escaped(out, *c);
            Some(i + 2)
        }
        _ => None,
    }
}

fn code_span(chars: &[char], i: usize, out: &mut String) -> Option<usize> {
    let ticks = chars[i..].iter().take_while(|c| **c == '`').count();
    let start = i + ticks;
    let mut j = start;
    while j < chars.len() {
        if chars[j] == '`' {
            let run = chars[j..].iter().take_while(|c| **c == '`').count();
            if run == ticks {
                out.push_str("<code>");
                out.push_str(&escape(text_of(&chars[start..j]).trim()));
                out.push_str("</code>");
                return Some(j + ticks);
            }
            j += run;
        } else {
            j += 1;
        }
    }
    None
}

/// `[text](url "title")`, or an image when `image` is set (then `i` is the
/// bracket after the `!`).
fn link(chars: &[char], i: usize, out: &mut String, depth: usize, image: bool) -> Option<usize> {
    let mut nesting = 0;
    let mut close = None;
    for (j, c) in chars.iter().enumerate().skip(i) {
        match c {
            '[' => nesting += 1,
            ']' => {
                nesting -= 1;
                if nesting == 0 {
                    close = Some(j);
                    break;
                }
            }
            _ => {}
        }
    }
    let close = close?;
    if chars.get(close + 1) != Some(&'(') {
        return None;
    }
    let mut parens = 0;
    let mut end = None;
    for (j, c) in chars.iter().enumerate().skip(close + 1) {
        match c {
            '(' => parens += 1,
            ')' => {
                parens -= 1;
                if parens == 0 {
                    end = Some(j);
                    break;
                }
            }
            '\n' => break,
            _ => {}
        }
    }
    let end = end?;
    let target = text_of(&chars[close + 2..end]);
    let target = target.trim();
    // An optional title follows the URL in quotes.
    let (url, title) = match target.split_once([' ', '\t']) {
        Some((url, rest)) => (url, rest.trim().trim_matches(['"', '\''])),
        None => (target, ""),
    };
    let url = url.trim_start_matches('<').trim_end_matches('>');
    let label = &chars[i + 1..close];
    if !is_safe_url(url) {
        // Not a link we want to offer; the text stays.
        inline_chars(label, out, depth + 1);
        return Some(end + 1);
    }
    if image {
        out.push_str("<img src=\"");
        out.push_str(&escape(url));
        out.push_str("\" alt=\"");
        out.push_str(&escape(&text_of(label)));
        out.push_str("\" loading=\"lazy\">");
    } else {
        out.push_str("<a href=\"");
        out.push_str(&escape(url));
        out.push('"');
        if !title.is_empty() {
            out.push_str(" title=\"");
            out.push_str(&escape(title));
            out.push('"');
        }
        if is_external(url) {
            out.push_str(" target=\"_blank\" rel=\"noopener noreferrer\"");
        }
        out.push('>');
        inline_chars(label, out, depth + 1);
        out.push_str("</a>");
    }
    Some(end + 1)
}

/// The value of `href` inside the attributes of a raw `<a ...>` tag.
fn href_of(attributes: &str) -> Option<String> {
    let lower = attributes.to_ascii_lowercase();
    let mut from = 0;
    loop {
        let at = from + lower[from..].find("href")?;
        from = at + 4;
        // Must be a whole attribute name, e.g. not `data-href`.
        let before_ok = at == 0
            || attributes[..at]
                .chars()
                .next_back()
                .is_some_and(char::is_whitespace);
        let rest = attributes[from..].trim_start();
        if !before_ok || !rest.starts_with('=') {
            continue;
        }
        let value = rest[1..].trim_start();
        let quote = value.chars().next()?;
        return if quote == '"' || quote == '\'' {
            let inner = &value[1..];
            inner.find(quote).map(|end| inner[..end].to_owned())
        } else {
            Some(
                value
                    .split(char::is_whitespace)
                    .next()
                    .unwrap_or("")
                    .to_owned(),
            )
        };
    }
}

/// Things starting with `<`: `<https://...>`, `<br>`, `<a href>`, simple
/// inline tags and their closing tags. Anything else is text.
fn angle(
    chars: &[char],
    i: usize,
    out: &mut String,
    open_tags: &mut Vec<&'static str>,
) -> Option<usize> {
    let end = (i + 1..chars.len())
        .take_while(|j| chars[*j] != '<' && chars[*j] != '\n' || *j == i + 1)
        .find(|j| chars[*j] == '>')?;
    let inner = text_of(&chars[i + 1..end]);
    let next = Some(end + 1);

    let lower = inner.to_ascii_lowercase();
    if (lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("mailto:"))
        && !inner.contains(char::is_whitespace)
    {
        open_link(out, &inner);
        out.push_str(&escape(&inner));
        out.push_str("</a>");
        return next;
    }

    if let Some(name) = lower.strip_prefix('/') {
        let name = name.trim();
        if open_tags.last().is_some_and(|t| *t == name) {
            let tag = open_tags.pop()?;
            out.push_str(&format!("</{tag}>"));
            return next;
        }
        return None;
    }

    let body = lower.trim_end_matches('/').trim_end();
    if body == "br" {
        out.push_str("<br>");
        return next;
    }
    if let Some(tag) = INLINE_TAGS.iter().find(|t| **t == body) {
        out.push_str(&format!("<{tag}>"));
        open_tags.push(tag);
        return next;
    }
    if body == "a" || body.starts_with("a ") || body.starts_with("a\t") {
        let href = href_of(&inner[1..])?;
        if !is_safe_url(&href) {
            return None;
        }
        open_link(out, &href);
        open_tags.push("a");
        return next;
    }
    None
}

fn is_word(c: Option<&char>) -> bool {
    c.is_some_and(|c| c.is_alphanumeric())
}

fn emphasis(chars: &[char], i: usize, out: &mut String, depth: usize) -> Option<usize> {
    let c = chars[i];
    let run = chars[i..].iter().take_while(|x| **x == c).count();
    let (marker, tag) = match (c, run) {
        ('~', 2) => ("~~", "del"),
        ('~', _) => return None,
        ('*', 1) => ("*", "em"),
        ('_', 1) => ("_", "em"),
        ('*', 2 | 3) => ("**", "strong"),
        ('_', 2 | 3) => ("__", "strong"),
        _ => return None,
    };
    let start = i + marker.len();
    // An opening marker is followed by text, and `_` does not open in a word.
    if chars.get(start).is_none_or(|x| x.is_whitespace()) {
        return None;
    }
    if c == '_' && i > 0 && is_word(chars.get(i - 1)) {
        return None;
    }
    let mut from = start + 1;
    loop {
        let close = find(chars, from, marker)?;
        let after = close + marker.len();
        let closes = !chars[close - 1].is_whitespace()
            && !(c == '_' && is_word(chars.get(after)))
            // `**` must not be the start of a longer run when closing `*`.
            && !(marker.len() == 1 && chars.get(after) == Some(&c) && chars[close - 1] != c);
        if closes {
            out.push_str(&format!("<{tag}>"));
            inline_chars(&chars[start..close], out, depth + 1);
            out.push_str(&format!("</{tag}>"));
            return Some(after);
        }
        from = close + 1;
    }
}

/// `&amp;`, `&#39;` and the like pass through; a lone `&` is escaped.
fn entity(chars: &[char], i: usize, out: &mut String) -> Option<usize> {
    let end = (i + 1..chars.len().min(i + 12)).find(|j| chars[*j] == ';')?;
    let name = &chars[i + 1..end];
    let valid = match name.split_first() {
        Some(('#', digits)) => !digits.is_empty() && digits.iter().all(char::is_ascii_digit),
        Some(_) => name.iter().all(char::is_ascii_alphanumeric),
        None => false,
    };
    if !valid {
        return None;
    }
    out.push('&');
    out.push_str(&text_of(name));
    out.push(';');
    Some(end + 1)
}

fn bare_url(chars: &[char], i: usize, out: &mut String) -> Option<usize> {
    if i > 0 && is_word(chars.get(i - 1)) {
        return None;
    }
    if !starts_with_ignore_case(chars, i, "http://")
        && !starts_with_ignore_case(chars, i, "https://")
    {
        return None;
    }
    let mut end = i;
    while end < chars.len() && !chars[end].is_whitespace() && !matches!(chars[end], '<' | '>' | '"')
    {
        end += 1;
    }
    while end > i
        && matches!(
            chars[end - 1],
            '.' | ',' | ';' | ':' | '!' | '?' | ')' | '\'' | '*'
        )
    {
        end -= 1;
    }
    let url = text_of(&chars[i..end]);
    if url.len() <= "https://".len() {
        return None;
    }
    open_link(out, &url);
    out.push_str(&escape(&url));
    out.push_str("</a>");
    Some(end)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paragraphs_headings_and_breaks() {
        assert_eq!(to_html("hello\nworld"), "<p>hello\nworld</p>\n");
        assert_eq!(to_html("a\n\nb"), "<p>a</p>\n<p>b</p>\n");
        assert_eq!(to_html("## Timers"), "<h2>Timers</h2>\n");
        assert_eq!(to_html("### What?\ntext"), "<h3>What?</h3>\n<p>text</p>\n");
        assert_eq!(to_html("#nope"), "<p>#nope</p>\n");
        assert_eq!(to_html("one<br/>\ntwo"), "<p>one<br>\ntwo</p>\n");
        assert_eq!(to_html("one  \ntwo"), "<p>one<br>\ntwo</p>\n");
        assert_eq!(to_html("---"), "<hr>\n");
    }

    #[test]
    fn emphasis_and_code() {
        assert_eq!(to_html("**Note: x**"), "<p><strong>Note: x</strong></p>\n");
        assert_eq!(
            to_html("a *b* _c_ ~~d~~"),
            "<p>a <em>b</em> <em>c</em> <del>d</del></p>\n"
        );
        assert_eq!(to_html("snake_case_name"), "<p>snake_case_name</p>\n");
        assert_eq!(to_html("2 * 3 * 4"), "<p>2 * 3 * 4</p>\n");
        assert_eq!(to_html("`<b>` tag"), "<p><code>&lt;b&gt;</code> tag</p>\n");
        assert_eq!(to_html("**a\nb**"), "<p><strong>a\nb</strong></p>\n");
        assert_eq!(
            to_html("```js\nlet a = '<x>';\n```"),
            "<pre><code>let a = &#39;&lt;x&gt;&#39;;\n</code></pre>\n"
        );
        assert_eq!(to_html("\\*not em\\*"), "<p>*not em*</p>\n");
    }

    #[test]
    fn links() {
        assert_eq!(
            to_html("[docs](https://valetudo.cloud/a?b=1&c=2)"),
            "<p><a href=\"https://valetudo.cloud/a?b=1&amp;c=2\" target=\"_blank\" rel=\"noopener noreferrer\">docs</a></p>\n"
        );
        assert_eq!(
            to_html("[here](#/valetudo/log \"The log\")"),
            "<p><a href=\"#/valetudo/log\" title=\"The log\">here</a></p>\n"
        );
        assert_eq!(
            to_html("see https://example.com/x."),
            "<p>see <a href=\"https://example.com/x\" target=\"_blank\" rel=\"noopener noreferrer\">https://example.com/x</a>.</p>\n"
        );
        assert_eq!(
            to_html("<https://example.com>"),
            "<p><a href=\"https://example.com\" target=\"_blank\" rel=\"noopener noreferrer\">https://example.com</a></p>\n"
        );
        // The raw anchors used by the bundled texts.
        assert_eq!(
            to_html("by <a href=\"https://hypfer.de\" rel=\"noopener\" target=\"_blank\">Sören Beye</a>, with"),
            "<p>by <a href=\"https://hypfer.de\" target=\"_blank\" rel=\"noopener noreferrer\">Sören Beye</a>, with</p>\n"
        );
        assert_eq!(
            to_html("![shot](https://example.com/a.png)"),
            "<p><img src=\"https://example.com/a.png\" alt=\"shot\" loading=\"lazy\"></p>\n"
        );
    }

    #[test]
    fn lists_quotes_and_tables() {
        assert_eq!(to_html("- a\n- b"), "<ul>\n<li>a</li>\n<li>b</li>\n</ul>\n");
        assert_eq!(
            to_html("1. a\n2. b"),
            "<ol>\n<li>a</li>\n<li>b</li>\n</ol>\n"
        );
        assert_eq!(to_html("3. a"), "<ol start=\"3\">\n<li>a</li>\n</ol>\n");
        assert_eq!(
            to_html("- a\n  - b\n  - c\n- d"),
            "<ul>\n<li>a\n<ul>\n<li>b</li>\n<li>c</li>\n</ul></li>\n<li>d</li>\n</ul>\n"
        );
        assert_eq!(
            to_html("* a\n\n* b"),
            "<ul>\n<li><p>a</p></li>\n<li><p>b</p></li>\n</ul>\n"
        );
        assert_eq!(
            to_html("text\n- a\n\nafter"),
            "<p>text</p>\n<ul>\n<li>a</li>\n</ul>\n<p>after</p>\n"
        );
        assert_eq!(
            to_html("Quoting:<br/>\n> one\n> two\n>\n> three\n\nend"),
            "<p>Quoting:<br></p>\n<blockquote>\n<p>one\ntwo</p>\n<p>three</p>\n</blockquote>\n<p>end</p>\n"
        );
        assert_eq!(
            to_html("| a | b |\n|---|:-:|\n| 1 | **2** |\n| 3 |"),
            "<table>\n<thead><tr><th>a</th><th>b</th></tr></thead>\n<tbody>\n<tr><td>1</td><td><strong>2</strong></td></tr>\n<tr><td>3</td><td></td></tr>\n</tbody>\n</table>\n"
        );
    }

    #[test]
    fn url_checks() {
        for ok in [
            "https://a.b/c",
            "HTTP://a",
            "mailto:a@b.c",
            "#/x",
            "/a/b",
            "./a:b",
            "a/b:c",
            "page.html",
        ] {
            assert!(is_safe_url(ok), "{ok}");
        }
        for bad in [
            "javascript:alert(1)",
            "JaVaScRiPt:alert(1)",
            " java\tscript:alert(1)",
            "java\nscript:alert(1)",
            "data:text/html,<script>",
            "vbscript:x",
            "file:///etc/passwd",
            "",
            "x:y",
        ] {
            assert!(!is_safe_url(bad), "{bad}");
        }
    }

    /// Every tag in rendered output must be one the renderer itself writes,
    /// with only the attributes it writes.
    fn assert_only_known_markup(html: &str) {
        const TAGS: &[&str] = &[
            "p",
            "br",
            "hr",
            "h1",
            "h2",
            "h3",
            "h4",
            "h5",
            "h6",
            "em",
            "strong",
            "del",
            "code",
            "pre",
            "blockquote",
            "ul",
            "ol",
            "li",
            "a",
            "img",
            "table",
            "thead",
            "tbody",
            "tr",
            "th",
            "td",
            "b",
            "i",
            "kbd",
            "sub",
            "sup",
            "u",
            "s",
        ];
        let mut rest = html;
        while let Some(at) = rest.find('<') {
            let end = rest[at..].find('>').map(|e| at + e).expect("unclosed tag");
            let tag = &rest[at + 1..end];
            assert!(!tag.contains('<'), "nested < in tag: {tag}");
            let body = tag.strip_prefix('/').unwrap_or(tag);
            let (name, attributes) = body.split_once(' ').unwrap_or((body, ""));
            assert!(TAGS.contains(&name), "unexpected tag <{tag}> in {html}");
            // Attributes: name="value" pairs from a fixed set; values hold no quotes.
            let mut attrs = attributes;
            while !attrs.trim().is_empty() {
                let (attr, after) = attrs.trim_start().split_once("=\"").expect("attribute");
                assert!(
                    matches!(
                        (name, attr),
                        ("a", "href" | "title" | "target" | "rel")
                            | ("img", "src" | "alt" | "loading")
                            | ("ol", "start")
                    ),
                    "unexpected attribute {attr} on <{name}> in {html}"
                );
                let (value, after) = after.split_once('"').expect("closing quote");
                assert!(!value.contains(['<', '>', '\'']), "unescaped value {value}");
                if attr == "href" || attr == "src" {
                    let value = value.replace("&amp;", "&");
                    assert!(is_safe_url(&value), "unsafe url {value}");
                }
                attrs = after;
            }
            rest = &rest[end + 1..];
        }
        assert!(!rest.contains('>') || !rest.contains('<'));
    }

    #[test]
    fn hostile_input_is_escaped() {
        let cases = [
            "<script>alert(1)</script>",
            "<img src=x onerror=alert(1)>",
            "<IMG SRC=\"javascript:alert(1)\">",
            "<a href=\"javascript:alert(1)\">x</a>",
            "<a href='JAVASCRIPT:alert(1)'>x</a>",
            "<a href=\"https://ok.example\" onclick=\"alert(1)\">x</a>",
            "<a href=\"https://x\" style=\"position:fixed\" onmouseover='alert(1)'>x</a>",
            "<a data-href=\"https://x\" href=\"javascript:1\">x</a>",
            "<a href=https://x\"onmouseover=alert(1)>x</a>",
            "[x](javascript:alert(1))",
            "[x](JaVaScRiPt:alert(1))",
            "[x](data:text/html;base64,PHNjcmlwdD4=)",
            "[x](https://a.b/\"onmouseover=\"alert(1))",
            "[x](https://a.b 'ti\"tle' onclick=1)",
            "[x](<javascript:alert(1)>)",
            "![a\" onerror=\"alert(1)](https://x/y.png)",
            "![a](javascript:alert(1))",
            "<https://x/\"onmouseover=\"alert(1)>",
            "https://x/\"><script>alert(1)</script>",
            "`</code><script>alert(1)</script>`",
            "```\n</code></pre><script>alert(1)</script>\n```",
            "# <svg onload=alert(1)>",
            "> <iframe src=//evil>",
            "- <b onclick=x>y</b>",
            "| <script>x</script> | b |\n|---|---|\n| <style> | </table><script> |",
            "<b>bold</b> <b >x</b> </b></i></a>",
            "<br onload=x> <br/ onload=x>",
            "&lt;script&gt; &#60;script&#62; &amp;lt; &x; &#x3c;",
            "<<script>script>alert(1)<</script>/script>",
            "<a href=\"https://x\"><a href=\"https://y\"><script>",
            "**<script>**</script>",
            "\\<script>",
            "<details open ontoggle=alert(1)>",
            "<a\nhref=\"javascript:alert(1)\">x</a>",
            "<a href=\"&#106;avascript:alert(1)\">x</a>",
        ];
        for case in cases {
            let html = to_html(case);
            assert_only_known_markup(&html);
            let lower = html.to_ascii_lowercase();
            for needle in [
                "<script",
                "<img src=x",
                "<svg",
                "<iframe",
                "<style",
                "<details",
            ] {
                assert!(!lower.contains(needle), "{needle} survived in {html}");
            }
        }
        // A link whose scheme is refused keeps its text but loses the link.
        assert_eq!(to_html("[x](javascript:alert(1))"), "<p>x</p>\n");
        assert_eq!(
            to_html("<script>alert(1)</script>"),
            "<p>&lt;script&gt;alert(1)&lt;/script&gt;</p>\n"
        );
        // Attributes other than href never make it through.
        assert_eq!(
            to_html("<a href=\"https://ok.example\" onclick=\"alert(1)\">x</a>"),
            "<p><a href=\"https://ok.example\" target=\"_blank\" rel=\"noopener noreferrer\">x</a></p>\n"
        );
        // An entity-encoded scheme stays inert: the ampersand is escaped, so
        // the browser sees a relative path, not a decoded `javascript:`.
        assert_eq!(
            to_html("<a href=\"&#106;avascript:alert(1)\">x</a>"),
            "<p><a href=\"&amp;#106;avascript:alert(1)\">x</a></p>\n"
        );
    }

    #[test]
    fn unbalanced_markup_is_closed() {
        assert_eq!(to_html("<b>open"), "<p><b>open</b></p>\n");
        assert_eq!(to_html("</b>"), "<p>&lt;/b&gt;</p>\n");
        assert_eq!(
            to_html("<a href=\"https://x\">open\n\nnext"),
            "<p><a href=\"https://x\" target=\"_blank\" rel=\"noopener noreferrer\">open</a></p>\n<p>next</p>\n"
        );
    }

    #[test]
    fn deep_nesting_is_bounded() {
        let quotes = ">".repeat(200) + " x";
        let html = to_html(&quotes);
        assert!(html.matches("<blockquote>").count() <= MAX_DEPTH + 1);
        assert_only_known_markup(&html);
        let stars = "*a ".repeat(500);
        assert_only_known_markup(&to_html(&stars));
        let brackets = "[".repeat(3000);
        assert_only_known_markup(&to_html(&brackets));
    }
}
