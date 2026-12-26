//! The Markdown of a note on its way in: finds its links and pictures, for the source to resolve.
use std::borrow::Cow;
use std::collections::HashMap;
use std::ops::Range;

use super::{AttachmentKind, ImportAttachment};

/// A link, embed or picture in a note.
pub(super) struct Reference<'a> {
    /// `![…](…)`, `![[…]]` or `<img>`, not a plain link.
    pub embed: bool,
    /// The alt text, a link's words, or what follows the first `|` of `![[…]]`.
    pub label: &'a str,
    /// As written: percent escapes are still in it.
    pub target: &'a str,
    /// All of it.
    pub original: &'a str,
}

/// The longest link looked for. Without an end, each bracket of an endless line would be
/// followed to the end of it.
const MAX_LINK: usize = 4096;

pub(super) enum Becomes {
    /// A marker for the file, behind a plain link's words. But a plain link stays if it goes
    /// round a picture or to something `Unsupported`: then its file is only reported.
    Attachment(ImportAttachment),
    Text(String),
    Unchanged,
}

/// Byte ranges of fenced blocks and inline code.
// ponytail: indented code blocks and code spans across lines aren't recognised.
fn code_ranges(text: &str) -> Vec<Range<usize>> {
    let mut out = vec![];
    let mut fence: Option<(u8, usize, usize)> = None; // char, length, start
    let mut at = 0;
    for line in text.split_inclusive('\n') {
        let t = line.trim_start();
        let c = t.bytes().next().unwrap_or(0);
        let run = t.bytes().take_while(|&b| b == c).count();
        let fences = (c == b'`' || c == b'~') && run >= 3;
        match fence {
            Some((open, len, start)) => {
                if fences && c == open && run >= len && t[run..].trim().is_empty() {
                    out.push(start..at + line.len());
                    fence = None;
                }
            }
            None if fences && !(c == b'`' && t[run..].contains('`')) => fence = Some((c, run, at)),
            None => {
                let b = line.as_bytes();
                let ticks = |i: usize| b[i..].iter().take_while(|&&x| x == b'`').count();
                let mut i = 0;
                while i < b.len() {
                    let n = ticks(i);
                    if n == 0 {
                        i += 1;
                        continue;
                    }
                    let mut j = i + n;
                    while j < b.len() && ticks(j) != n {
                        j += ticks(j).max(1);
                    }
                    if j < b.len() {
                        out.push(at + i..at + j + n);
                        i = j + n;
                    } else {
                        i += n;
                    }
                }
            }
        }
        at += line.len();
    }
    if let Some((_, _, start)) = fence {
        out.push(start..text.len());
    }
    out
}

/// The destination of a Markdown link starting right after `(`, and the bytes used up to `)`.
fn destination(s: &str) -> Option<(&str, usize)> {
    let mut depth = 0;
    for (i, c) in s.char_indices() {
        match c {
            '(' => depth += 1,
            ')' if depth > 0 => depth -= 1,
            ')' => {
                let mut d = s[..i].trim();
                if let Some(angled) = d.strip_prefix('<') {
                    d = angled.split('>').next().unwrap_or(angled);
                } else if d.ends_with(['"', '\''])
                    && let Some(at) = d.find(" \"").or_else(|| d.find(" '"))
                {
                    d = d[..at].trim_end();
                }
                return Some((d, i + 1));
            }
            _ => {}
        }
    }
    None
}

/// `[label]: destination` lines, by lowercased label.
fn definition(line: &str) -> Option<(String, &str)> {
    let t = line.trim_start_matches(' ');
    if line.len() - t.len() > 3 {
        return None;
    }
    let (label, rest) = t.strip_prefix('[')?.split_once("]:")?;
    let rest = rest.trim();
    let dest = match rest.strip_prefix('<') {
        Some(angled) => angled.split('>').next()?,
        None => {
            // Only a title may follow, else this is prose that looks like a definition.
            let (dest, title) = rest.split_once([' ', '\t']).unwrap_or((rest, ""));
            if !title.is_empty() && !title.trim_start().starts_with(['"', '\'', '(']) {
                return None;
            }
            dest
        }
    };
    Some((label.to_lowercase(), dest))
}

type Definitions<'a> = HashMap<String, &'a str>;

/// The label of a `[label]` at the start of `s`.
pub(super) fn label(s: &str) -> Option<&str> {
    s.strip_prefix('[')?;
    let mut depth = 0;
    let (close, _) = s.char_indices().find(|&(_, c)| {
        depth += i32::from(c == '[') - i32::from(c == ']');
        depth == 0
    })?;
    Some(&s[1..close])
}

/// A link's label, its destination and the bytes used.
type Link<'a> = (Cow<'a, str>, Cow<'a, str>, usize);

/// `[label](dest)`, `[label][ref]`, `[label][]` or `[label]` at the start of `s`.
fn link<'a>(s: &'a str, defs: &Definitions<'a>) -> Option<Link<'a>> {
    let label = label(s)?;
    let close = label.len() + 1;
    let after = &s[close + 1..];
    if let Some(inline) = after.strip_prefix('(') {
        let (dest, n) = destination(inline)?;
        return Some((label.into(), dest.into(), close + 2 + n));
    }
    let (name, used) = match after.strip_prefix('[').and_then(|a| a.split_once(']')) {
        Some(("", _)) => (label, close + 3),
        Some((name, _)) => (name, close + 3 + name.len()),
        None => (label, close + 1),
    };
    let dest = *defs.get(&name.to_lowercase())?;
    Some((label.into(), dest.into(), used))
}

/// The `alt` and `src` of an `<img …>` tag at the start of `s`.
fn img_tag(s: &str) -> Option<Link<'static>> {
    let space = |c: char| c.is_ascii_whitespace() || c == '/';
    if !s.get(..4)?.eq_ignore_ascii_case("<img") || !s[4..].starts_with(space) {
        return None;
    }
    let mut rest = &s[4..];
    let (mut src, mut alt) = (None, String::new());
    loop {
        rest = rest.trim_start_matches(space);
        if let Some(after) = rest.strip_prefix('>') {
            return Some((alt.into(), src?, s.len() - after.len()));
        }
        let end = rest.find(|c| space(c) || c == '=' || c == '>')?;
        let name = &rest[..end];
        rest = rest[end..].trim_start();
        let Some(value) = rest.strip_prefix('=') else {
            continue;
        };
        let value = value.trim_start();
        let (value, after) = match value.chars().next()? {
            q @ ('"' | '\'') => value[1..].split_once(q)?,
            _ => value.split_at(value.find(|c: char| c.is_ascii_whitespace() || c == '>')?),
        };
        let value = value.replace("&amp;", "&");
        if name.eq_ignore_ascii_case("src") {
            src = Some(value.into());
        } else if name.eq_ignore_ascii_case("alt") {
            alt = value;
        }
        rest = after;
    }
}

/// The first line of `s`: links don't span lines.
fn line(s: &str) -> &str {
    &s[..s.find('\n').unwrap_or(s.len())]
}

/// The embed or picture at the start of `s`.
fn embed<'a>(s: &'a str, defs: &Definitions<'a>) -> Option<Link<'a>> {
    let line = line(s);
    if let Some(rest) = line.strip_prefix("![[") {
        let inner = &rest[..rest.find("]]")?];
        let (target, label) = inner.split_once('|').unwrap_or((inner, ""));
        return Some((label.into(), target.trim().into(), inner.len() + 5));
    }
    img_tag(s).or_else(|| {
        let (label, dest, used) = link(line.strip_prefix('!')?, defs)?;
        Some((label, dest, used + 1))
    })
}

pub(crate) fn is_tag_char(c: char) -> bool {
    c.is_alphanumeric() || "_-/".contains(c) || ('\u{300}'..='\u{36f}').contains(&c)
}

/// Every link, embed and `<img>` outside code goes to `resolve`; `[[x]]` without `!` doesn't.
/// `tags`: collects inline #tags, if given. `text` must not hold a U+FFFC of its own.
pub(super) fn rewrite(
    text: &str,
    mut tags: Option<&mut Vec<String>>,
    resolve: &mut dyn FnMut(Reference) -> Becomes,
) -> (String, Vec<ImportAttachment>) {
    let code = code_ranges(text);
    let code_at = |at: usize| {
        let next = code.partition_point(|r| r.end <= at);
        code.get(next).filter(|r| r.start <= at)
    };
    let mut defs = Definitions::new();
    let mut at = 0;
    for line in text.split_inclusive('\n') {
        if code_at(at).is_none()
            && let Some((label, dest)) = definition(line)
        {
            defs.entry(label).or_insert(dest);
        }
        at += line.len();
    }
    let (mut body, mut attachments) = (String::new(), vec![]);
    let mut i = 0;
    let mut prev = ' ';
    while i < text.len() {
        if let Some(r) = code_at(i) {
            body.push_str(&text[i..r.end]);
            i = r.end;
            prev = '`';
            continue;
        }
        let rest = &text[i..];
        let c = rest.chars().next().expect("on a char boundary");
        // A definition line stays as written: its `[label]` isn't a use.
        if c == '[' && (i == 0 || text[..i].trim_end_matches(' ').ends_with('\n')) {
            let line = rest.split_inclusive('\n').next().unwrap_or(rest);
            if definition(line).is_some() {
                body.push_str(line);
                i += line.len();
                prev = '\n';
                continue;
            }
        }
        let near = &rest[..rest.floor_char_boundary(MAX_LINK)];
        let found = match c {
            '!' | '<' if prev != '\\' => embed(near, &defs),
            // Not `![`, `[[`, the `[ref]` of `[text][ref]` or an escaped bracket.
            '[' if !matches!(prev, '!' | '[' | ']' | '\\') && !rest.starts_with("[[") => {
                link(line(near), &defs)
            }
            _ => None,
        };
        if let Some((label, target, used)) = found {
            let embed = c != '[';
            let becomes = resolve(Reference {
                embed,
                label: &label,
                target: &target,
                original: &rest[..used],
            });
            let text = match becomes {
                Becomes::Unchanged => None,
                Becomes::Text(text) => Some(text),
                Becomes::Attachment(mut a) => {
                    // Replacing a link around a picture would drop the picture inside.
                    if !embed
                        && (label.contains("![") || label.to_ascii_lowercase().contains("<img"))
                    {
                        a.kind = match a.kind {
                            AttachmentKind::Image => AttachmentKind::Unsupported("Image".into()),
                            AttachmentKind::Audio => {
                                AttachmentKind::Unsupported("Recording".into())
                            }
                            other => other,
                        };
                    }
                    let stays = !embed && matches!(a.kind, AttachmentKind::Unsupported(_));
                    let marker = format!("\u{FFFC}{}\u{FFFC}", attachments.len());
                    attachments.push(a);
                    if stays {
                        None
                    } else if embed || label.is_empty() {
                        Some(marker)
                    } else {
                        // The link's words stay, in front of what it pointed to.
                        Some(format!("{label} {marker}"))
                    }
                }
            };
            if let Some(text) = text {
                body.push_str(&text);
                i += used;
                prev = ')';
                continue;
            }
        }
        if c == '#'
            && prev.is_whitespace()
            && let Some(tags) = tags.as_deref_mut()
        {
            let tag: String = rest[1..].chars().take_while(|&c| is_tag_char(c)).collect();
            if tag.chars().any(char::is_alphabetic) && !tags.contains(&tag) {
                tags.push(tag);
            }
        }
        body.push(c);
        prev = c;
        i += c.len_utf8();
    }
    (body, attachments)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_source_is_asked_about_links_and_pictures_only() {
        let text = "[to *it*](inkdrop://note:a \"t\") ![A map](inkdrop://file:b) [[Plan]] #tag\n\
                    `[c](inkdrop://note:c)` <img src='inkdrop://file:d' alt=x> ![[e.png|30]]";
        let mut asked = vec![];
        let (body, attachments) = rewrite(text, None, &mut |r| {
            asked.push((r.embed, r.label.to_string(), r.target.to_string()));
            match r.original {
                "[to *it*](inkdrop://note:a \"t\")" => Becomes::Text("[[A]]".into()),
                _ => Becomes::Unchanged,
            }
        });
        let asked: Vec<_> = (asked.iter())
            .map(|(e, l, t)| (*e, l.as_str(), t.as_str()))
            .collect();
        assert_eq!(
            asked,
            [
                (false, "to *it*", "inkdrop://note:a"),
                (true, "A map", "inkdrop://file:b"),
                (true, "x", "inkdrop://file:d"),
                (true, "30", "e.png"),
            ]
        );
        assert_eq!(
            body,
            text.replace("[to *it*](inkdrop://note:a \"t\")", "[[A]]")
        );
        assert!(attachments.is_empty());
    }
}
