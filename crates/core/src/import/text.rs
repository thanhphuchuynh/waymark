//! The Markdown of a note on its way in: finds its links and pictures, for the source to resolve.
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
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

/// The longest link, or pair of code marks, looked for. Without an end, each mark of an endless
/// line would be followed to the end of it.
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
pub(super) fn code_ranges(text: &str) -> Vec<Range<usize>> {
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
                    let end = b.len().min(i + MAX_LINK);
                    while j < end && ticks(j) != n {
                        j += ticks(j).max(1);
                    }
                    if j < end {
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

/// The code range that holds `at`.
pub(super) fn code_at(code: &[Range<usize>], at: usize) -> Option<&Range<usize>> {
    let next = code.partition_point(|r| r.end <= at);
    code.get(next).filter(|r| r.start <= at)
}

/// Every `[` and `(` that closes on its line, and where. Found in one go: with a search from
/// each bracket, a line full of them would be read over and over.
fn brackets(text: &str) -> Vec<(usize, usize)> {
    let (mut out, mut square, mut round) = (vec![], vec![], vec![]);
    for (at, b) in text.bytes().enumerate() {
        match b {
            b'[' => square.push(at),
            b'(' => round.push(at),
            b']' => out.extend(square.pop().map(|open| (open, at))),
            b')' => out.extend(round.pop().map(|open| (open, at))),
            b'\n' => {
                square.clear();
                round.clear();
            }
            _ => {}
        }
    }
    out.sort_unstable();
    out
}

/// The destination in what stands between the `(` and `)` of a Markdown link.
fn destination(s: &str) -> &str {
    let d = s.trim();
    if let Some(angled) = d.strip_prefix('<') {
        return angled.split('>').next().unwrap_or(angled);
    }
    if d.ends_with(['"', '\''])
        && let Some(at) = d.find(" \"").or_else(|| d.find(" '"))
    {
        return d[..at].trim_end();
    }
    d
}

/// `[label]: destination` lines, by lowercased label.
fn definition(line: &str) -> Option<(String, &str)> {
    let t = line.trim_start_matches(' ');
    if line.len() - t.len() > 3 {
        return None;
    }
    let (label, rest) = t.strip_prefix('[')?.split_once("]:")?;
    if label.starts_with('^') {
        return None; // a footnote: its text may be a picture
    }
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

struct Link<'a> {
    label: Cow<'a, str>,
    target: Cow<'a, str>,
    /// Where its words are, which may hold pictures. Empty, at its end, where none can.
    words: Range<usize>,
    end: usize,
}

/// A text, for finding the links in it.
struct Links<'a> {
    text: &'a str,
    brackets: Vec<(usize, usize)>,
    defs: Definitions<'a>,
}

impl<'a> Links<'a> {
    /// Where the bracket at `open` closes.
    fn close(&self, open: usize) -> Option<usize> {
        let n = self.brackets.binary_search_by_key(&open, |b| b.0).ok()?;
        Some(self.brackets[n].1)
    }

    /// What stands in the `[[…]]` at `at`.
    fn wiki(&self, at: usize) -> Option<Range<usize>> {
        let inner = at + 2..self.close(at + 1)?;
        (self.text[at..].starts_with("[[") && self.close(at)? == inner.end + 1).then_some(inner)
    }

    /// `[label](dest)`, `[label][ref]`, `[label][]` or `[label]` at `at`.
    fn link(&self, at: usize) -> Option<Link<'a>> {
        let words = at + 1..self.close(at)?;
        let after = words.end + 1;
        let (target, end) = if self.text[after..].starts_with('(') {
            let close = self.close(after)?;
            (destination(&self.text[after + 1..close]), close + 1)
        } else {
            // `after` may also be another bracket, or the end.
            let named = self.text[after..].starts_with('[');
            let close = self.close(after).filter(|_| named);
            let name = close.map_or(words.clone(), |close| after + 1..close);
            let name = if name.is_empty() { words.clone() } else { name };
            if self.defs.is_empty() {
                return None;
            }
            let target = *self.defs.get(&self.text[name].to_lowercase())?;
            (target, close.map_or(after, |close| close + 1))
        };
        Some(Link {
            label: self.text[words.clone()].into(),
            target: target.into(),
            words,
            end,
        })
    }

    /// The embed or picture at `at`.
    fn embed(&self, at: usize) -> Option<Link<'a>> {
        let rest = &self.text[at..];
        if rest.starts_with("![[") {
            let inner = self.wiki(at + 1)?;
            let end = inner.end + 2;
            // In a table the `|` is written `\|`.
            let (target, label) = match self.text[inner.clone()].split_once('|') {
                Some((target, label)) => (target.strip_suffix('\\').unwrap_or(target), label),
                None => (&self.text[inner], ""),
            };
            return Some(Link {
                label: label.into(),
                target: target.trim().into(),
                words: end..end,
                end,
            });
        }
        if rest.starts_with("![") {
            return self.link(at + 1);
        }
        let (alt, src, used) = img_tag(&rest[..rest.floor_char_boundary(MAX_LINK)])?;
        let end = at + used;
        Some(Link {
            label: alt.into(),
            target: src.into(),
            words: end..end,
            end,
        })
    }
}

/// The `alt` and `src` of an `<img …>` tag at the start of `s`, and the bytes used.
fn img_tag(s: &str) -> Option<(String, String, usize)> {
    let space = |c: char| c.is_ascii_whitespace() || c == '/';
    if !s.get(..4)?.eq_ignore_ascii_case("<img") || !s[4..].starts_with(space) {
        return None;
    }
    let mut rest = &s[4..];
    let (mut src, mut alt) = (None, String::new());
    loop {
        rest = rest.trim_start_matches(space);
        if let Some(after) = rest.strip_prefix('>') {
            return Some((alt, src?, s.len() - after.len()));
        }
        let end = rest.find(|c| space(c) || c == '=' || c == '>')?;
        let name = &rest[..end];
        if name.contains('<') {
            return None; // the next tag already: this one has no end
        }
        rest = rest[end..].trim_start();
        let Some(value) = rest.strip_prefix('=') else {
            continue;
        };
        let value = value.trim_start();
        let (value, after) = match value.chars().next()? {
            q @ ('"' | '\'') => value[1..].split_once(q)?,
            _ => value.split_at(value.find(|c: char| c.is_ascii_whitespace() || "<>".contains(c))?),
        };
        let value = value.replace("&amp;", "&");
        if name.eq_ignore_ascii_case("src") {
            src = Some(value);
        } else if name.eq_ignore_ascii_case("alt") {
            alt = value;
        }
        rest = after;
    }
}

pub(crate) fn is_tag_char(c: char) -> bool {
    c.is_alphanumeric() || "_-/".contains(c) || ('\u{300}'..='\u{36f}').contains(&c)
}

/// Where what starts at `at` ends, if a `#` in it is never a tag: `[[…]]` or an HTML tag.
fn no_tags(links: &Links, at: usize) -> Option<usize> {
    let rest = &links.text[at..];
    if rest.starts_with("[[") {
        return Some(links.wiki(at)?.end + 2);
    }
    let html = rest.strip_prefix('<')?;
    if !html.starts_with(|c: char| c.is_ascii_alphabetic() || c == '/') {
        return None;
    }
    let end = html[..html.floor_char_boundary(MAX_LINK)].find('>')?;
    (!html[..end].contains('\n')).then_some(at + 1 + end)
}

/// Every link, embed and `<img>` outside code goes to `resolve`; `[[x]]` without `!` doesn't.
/// `tags`: collects inline #tags, if given. `text` must not hold a U+FFFC of its own.
pub(super) fn rewrite(
    text: &str,
    mut tags: Option<&mut Vec<String>>,
    resolve: &mut dyn FnMut(Reference) -> Becomes,
) -> (String, Vec<ImportAttachment>) {
    let code = code_ranges(text);
    let mut defs = Definitions::new();
    let mut at = 0;
    for line in text.split_inclusive('\n') {
        if code_at(&code, at).is_none()
            && let Some((label, dest)) = definition(line)
        {
            defs.entry(label).or_insert(dest);
        }
        at += line.len();
    }
    let links = Links {
        text,
        brackets: brackets(text),
        defs,
    };
    let mut seen: HashSet<String> = tags.iter().flat_map(|t| t.iter().cloned()).collect();
    let (mut body, mut attachments) = (String::new(), vec![]);
    let mut i = 0;
    let mut prev = ' ';
    // Of the links that stay, what follows their words: `](…)`.
    let mut tails: Vec<Range<usize>> = vec![];
    // Up to where a `#` is part of a link, and a `[` part of one that is an attachment already.
    let (mut untagged, mut taken) = (0, 0);
    while i < text.len() {
        if let Some(r) = code_at(&code, i) {
            body.push_str(&text[i..r.end]);
            i = r.end;
            prev = '`';
            continue;
        }
        if let Some(tail) = tails.pop_if(|t| t.start <= i) {
            if i < tail.end {
                body.push_str(&text[i..tail.end]);
                i = tail.end;
                prev = char::from(text.as_bytes()[i - 1]);
            }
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
        let found = match c {
            '!' | '<' if prev != '\\' => links.embed(i),
            // Not `![`, `[[`, the `[ref]` of `[text][ref]` or an escaped bracket.
            '[' if i >= taken
                && !matches!(prev, '!' | '[' | ']' | '\\')
                && !rest.starts_with("[[") =>
            {
                links.link(i)
            }
            _ => None,
        };
        if let Some(link) = found.filter(|l| l.end - i <= MAX_LINK) {
            let (embed, label) = (c != '[', &link.label);
            let becomes = resolve(Reference {
                embed,
                label,
                target: &link.target,
                original: &text[i..link.end],
            });
            let new = match becomes {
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
                        taken = link.words.end;
                        None
                    } else if embed || label.is_empty() {
                        Some(marker)
                    } else {
                        // The link's words stay, in front of what it pointed to.
                        Some(format!("{label} {marker}"))
                    }
                }
            };
            if let Some(new) = new {
                body.push_str(&new);
                i = link.end;
                prev = ')';
                continue;
            }
            // It stays: only its words are looked at.
            body.push_str(&text[i..link.words.start]);
            i = link.words.start;
            prev = char::from(text.as_bytes()[i - 1]);
            untagged = untagged.max(link.end);
            tails.push(link.words.end..link.end);
            continue;
        }
        if i >= untagged
            && let Some(end) = no_tags(&links, i)
        {
            untagged = end;
        }
        if c == '#'
            && i >= untagged
            && prev.is_whitespace()
            && let Some(tags) = tags.as_deref_mut()
        {
            let tag: String = rest[1..].chars().take_while(|&c| is_tag_char(c)).collect();
            let tag = tag.trim_matches('/');
            if tag.chars().any(char::is_alphabetic) && seen.insert(tag.into()) {
                tags.push(tag.into());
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
