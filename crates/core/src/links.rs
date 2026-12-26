//! `[[title]]` links between notes, found the way the Mac styler finds them.

use std::ops::Range;

use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

/// The most notes `unlinked_mentions` gives.
pub const MENTIONS_MAX: usize = 200;

/// How many characters around a place are read to tell what it is part of.
const REACH: usize = 2048;

/// The characters an excerpt aims for.
const EXCERPT: usize = 160;

/// Where the `[[…]]` links are (bytes, brackets included), outside code spans and fenced code.
pub(crate) fn wiki_links(body: &str) -> Vec<Range<usize>> {
    let mut out = vec![];
    for (at, line) in prose_lines(body) {
        let code = code_spans(line);
        let mut i = 0;
        while let Some(open) = line[i..].find("[[").map(|p| i + p) {
            let inner = &line[open + 2..];
            match inner.find(['[', ']']) {
                Some(n) if n > 0 && inner[n..].starts_with("]]") => {
                    i = open + n + 4;
                    if !meets(&code, &(open..i)) {
                        out.push(at + open..at + i);
                    }
                }
                _ => i = open + 1,
            }
        }
    }
    out
}

/// The lines outside fenced code, each with where it starts.
fn prose_lines(body: &str) -> impl Iterator<Item = (usize, &str)> {
    // The open fence's character and length.
    let mut fence: Option<(u8, usize)> = None;
    let mut start = 0;
    body.split_inclusive('\n').filter_map(move |line| {
        let at = start;
        start += line.len();
        let line = line.trim_end_matches(['\n', '\r']);
        let indent = line.len() - line.trim_start_matches(' ').len();
        let marker = line.as_bytes().get(indent).copied().unwrap_or(0);
        let run = run_of(&line.as_bytes()[indent..], marker);
        if indent <= 3 && run >= 3 && matches!(marker, b'`' | b'~') {
            let rest = &line[indent + run..];
            match fence {
                // "```npm i``` installs it" is a line with code in it.
                None if marker == b'~' || !rest.contains('`') => {
                    fence = Some((marker, run));
                    return None;
                }
                Some((c, n))
                    if c == marker && run >= n && rest.trim_matches([' ', '\t']).is_empty() =>
                {
                    fence = None;
                    return None;
                }
                _ => {}
            }
        }
        fence.is_none().then_some((at, line))
    })
}

fn run_of(s: &[u8], c: u8) -> usize {
    s.iter().take_while(|&&b| b == c).count()
}

/// Whether one of `ranges`, which are in order and apart, shares something with `r`.
fn meets(ranges: &[Range<usize>], r: &Range<usize>) -> bool {
    let next = ranges.partition_point(|x| x.end <= r.start);
    ranges.get(next).is_some_and(|x| x.start < r.end)
}

/// Inline code, as the styler's ``(`+)(.+?)\1``: the longest opening run that closes, with
/// something in between.
fn code_spans(line: &str) -> Vec<Range<usize>> {
    // The runs of marks, and how long the longest is from each one on.
    let mut runs: Vec<(Range<usize>, usize)> = vec![];
    for (i, _) in line.match_indices('`') {
        match runs.last_mut() {
            Some((run, _)) if run.end == i => run.end += 1,
            _ => runs.push((i..i + 1, 0)),
        }
    }
    let mut longest = 0;
    for (run, from_here) in runs.iter_mut().rev() {
        longest = longest.max(run.len());
        *from_here = longest;
    }
    let (mut out, mut n, mut end) = (vec![], 0, 0);
    while let Some((run, _)) = runs.get(n) {
        // The last code may have taken some of the run.
        let open = run.start.max(end);
        let marks = run.end - open;
        // Marks around marks, or up to a later run.
        let within = marks.saturating_sub(1) / 2;
        let across = marks.min(runs.get(n + 1).map_or(0, |r| r.1));
        if across > within {
            n += 1;
            while runs[n].0.len() < across {
                n += 1;
            }
            end = runs[n].0.start + across;
        } else if within > 0 {
            end = open + 2 * within + 1;
        } else {
            n += 1;
            continue;
        }
        out.push(open..end);
    }
    out
}

/// What a title and a link to it are compared by. NFC: a title from a Mac file name may be
/// decomposed, while the link to it is typed composed.
pub(crate) fn key(title: &str) -> String {
    title.trim().nfc().collect::<String>().to_lowercase()
}

/// The links to the title key `target`.
pub(crate) fn links_to(body: &str, target: &str) -> impl Iterator<Item = Range<usize>> {
    wiki_links(body)
        .into_iter()
        .filter(move |r| key(&body[r.start + 2..r.end - 2]) == target)
}

/// The first of them.
pub(crate) fn link_to(body: &str, target: &str) -> Option<Range<usize>> {
    links_to(body, target).next()
}

/// Whether `[[` … `]]` can hold this title. A `|` would split a table cell.
pub(crate) fn holds(title: &str) -> bool {
    let title = title.trim();
    !title.is_empty() && !title.contains(['[', ']', '`', '|', '\n', '\r'])
}

/// Whether notes can mention this title: 3 characters or more, and nothing a link can't hold.
pub(crate) fn mentionable(title: &str) -> bool {
    title.trim().nfc().count() >= 3 && !title.trim().contains(['[', ']', '\n'])
}

/// The first place `title` stands in the text as a whole phrase (bytes), ignoring case and
/// Unicode form, and not already in a link, an address or code.
pub(crate) fn mention(body: &str, title: &str) -> Option<Range<usize>> {
    let mut needle = String::new();
    fold(&mut needle, title.trim());
    let step = needle.chars().next()?.len_utf8();
    let linked = wiki_links(body);
    let word = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
    prose_lines(body).find_map(|(at, line)| {
        // The line folded, and where each letter (with its marks) starts in both.
        let (mut folded, mut cuts) = (String::new(), vec![]);
        let mut from = 0;
        let starts = line.char_indices().filter(|&(_, c)| !is_mark(c));
        for to in starts.map(|(i, _)| i).chain([line.len()]) {
            if to > from {
                cuts.push((folded.len(), from));
                fold(&mut folded, &line[from..to]);
                from = to;
            }
        }
        cuts.push((folded.len(), line.len()));
        // `None` inside a letter: a mention never ends before one of its marks.
        let original = |f: usize| {
            let i = cuts.binary_search_by_key(&f, |c| c.0).ok()?;
            Some(cuts[i].1)
        };
        let mut skip = code_spans(line);
        skip.extend(addresses(line));
        // An address may hold another, or code.
        skip.sort_by_key(|s| s.start);
        skip.dedup_by(|next, last| {
            let joined = next.start <= last.end;
            if joined {
                last.end = last.end.max(next.end);
            }
            joined
        });
        let mut next = 0;
        while let Some(f) = folded[next..].find(&needle).map(|p| next + p) {
            next = f + step;
            let (Some(start), Some(end)) = (original(f), original(f + needle.len())) else {
                continue;
            };
            let before = line[..start].chars().rev().find(|&c| !is_mark(c));
            let hit = at + start..at + end;
            if !word(before)
                && !word(line[end..].chars().next())
                && !in_a_name(line, start, end)
                && !meets(&skip, &(start..end))
                && !meets(&linked, &hit)
            {
                return Some(hit);
            }
        }
        None
    })
}

/// Whether what is around `line[start..end]` makes it part of an address, a path or a file
/// name, which a link would break. Missing a mention is better than that.
fn in_a_name(line: &str, start: usize, end: usize) -> bool {
    let (head, tail) = (&line[..start], &line[end..]);
    let in_word = |c: &char| !c.is_whitespace();
    let at = head.chars().rev().take(REACH).take_while(in_word);
    if at
        .chain(tail.chars().take(REACH).take_while(in_word))
        .any(|c| c == '@')
    {
        return true;
    }
    // A `.`, `/` or `_` with more of the name on its other side; a sentence's dots have none.
    // Underscores alone are emphasis (`__bold__`, `_italics_.`): a name goes on past them.
    fn joins(mut around: impl Iterator<Item = char>) -> bool {
        match around.next() {
            Some('.') => around.next().is_some_and(char::is_alphanumeric),
            Some('/') => around
                .next()
                .is_some_and(|c| c.is_alphanumeric() || "~./_".contains(c)),
            Some('_') => around
                .find(|&c| c != '_')
                .is_some_and(char::is_alphanumeric),
            _ => false,
        }
    }
    joins(head.chars().rev().filter(|&c| !is_mark(c))) || joins(tail.chars())
}

fn is_mark(c: char) -> bool {
    // No ASCII character is one: skips the table for most text.
    !c.is_ascii() && is_combining_mark(c)
}

/// Appends `s` as mentions compare it: decomposed and lower case.
fn fold(out: &mut String, s: &str) {
    // Most text, and much faster than decomposing it.
    if s.is_ascii() {
        out.extend(s.chars().map(|c| c.to_ascii_lowercase()));
        return;
    }
    let lower = s.nfd().flat_map(char::to_lowercase);
    // Both sigmas are one letter.
    out.extend(lower.map(|c| if c == 'ς' { 'σ' } else { c }));
}

/// Markdown links and images, and bare `scheme://` addresses: a mention there is not prose.
fn addresses(line: &str) -> Vec<Range<usize>> {
    let mut out = vec![];
    let mut i = 0;
    while let Some(mid) = line[i..].find("](").map(|p| i + p) {
        i = mid + 2;
        let mut back = line[..mid].char_indices().rev().take(REACH);
        let Some((open, _)) = back.find(|&(_, c)| c == '[') else {
            continue;
        };
        // An address may hold brackets of its own.
        let mut depth = 0;
        let close = line[i..].char_indices().take(REACH).find(|&(_, c)| {
            depth += match c {
                '(' => 1,
                ')' => -1,
                _ => 0,
            };
            depth < 0
        });
        if let Some((close, _)) = close {
            out.push(open..i + close + 1);
        } else if line[i..].chars().nth(REACH).is_some() {
            // Too long an address to read through: its label is left alone all the same.
            out.push(open..i);
        }
    }
    let mut at = 0;
    for word in line.split_inclusive(char::is_whitespace) {
        if let Some(colon) = word.find("://") {
            let scheme = |c: char| c.is_ascii_alphanumeric() || "+-.".contains(c);
            let start = word[..colon].trim_end_matches(scheme).len();
            out.push(at + start..at + word.trim_end().len());
        }
        at += word.len();
    }
    out
}

/// The text before `hit`, `hit`, and the text after it: its line, cut to about 160 characters.
pub(crate) fn excerpt(body: &str, hit: Range<usize>) -> (String, String, String) {
    let from = body[..hit.start].rfind('\n').map_or(0, |p| p + 1);
    let to = body[hit.end..]
        .find('\n')
        .map_or(body.len(), |p| hit.end + p);
    let before = body[from..hit.start].trim_start();
    let after = body[hit.end..to].trim_end();
    let hit = &body[hit];
    let room = EXCERPT.saturating_sub(hit.chars().count());
    let (b, a) = (before.chars().count(), after.chars().count());
    // Half each side; what one side doesn't need goes to the other.
    let keep_b = b.min((room / 2).max(room.saturating_sub(a)));
    let keep_a = a.min(room - keep_b);
    let before = if keep_b < b {
        let tail: String = before.chars().skip(b - keep_b).collect();
        format!("…{tail}")
    } else {
        before.to_string()
    };
    let after = if keep_a < a {
        let head: String = after.chars().take(keep_a).collect();
        format!("{head}…")
    } else {
        after.to_string()
    };
    (before, hit.to_string(), after)
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;
    use std::thread;
    use std::time::Duration;

    use super::*;

    fn found(body: &str) -> Vec<&str> {
        wiki_links(body).into_iter().map(|r| &body[r]).collect()
    }

    #[test]
    fn links_are_found_outside_code() {
        assert_eq!(found("see [[A]] and [[b c]]"), ["[[A]]", "[[b c]]"]);
        assert_eq!(found("é\r\n[[[A]] ` [[B]]"), ["[[A]]", "[[B]]"]);
        for none in [
            "`[[A]]`",
            "``a ` [[A]]``",
            "```\n[[A]]\n```",
            "~~~\n```\n[[A]]\n~~~",
            "  ```swift\n[[A]]",
            "[[A\nB]]",
            "[[]]",
        ] {
            assert!(found(none).is_empty(), "{none:?}");
        }
        assert_eq!(found("```\nx\n```\n[[A]] `x`"), ["[[A]]"]);
        // A fence closes only with as many marks, and starts within 3 spaces.
        assert!(found("````\n```\n[[A]]\n````").is_empty());
        assert_eq!(found("    ```\n[[A]]"), ["[[A]]"]);
    }

    #[test]
    fn a_fence_is_what_the_editors_show_as_one() {
        // A line with code in it opens nothing: links on it and below it are links.
        for line in ["```npm i``` installs it", "```x```", "  ````a``` b`"] {
            let body = format!("{line} [[A]]\n[[B]]");
            assert_eq!(found(&body), ["[[A]]", "[[B]]"], "{line}");
        }
        // Tildes may have backticks behind them, and a language may stand after either.
        for open in ["~~~ `x`", "~~~", "``` rust", "```c++ x"] {
            assert!(found(&format!("{open}\n[[A]]")).is_empty(), "{open}");
        }
        // Only a bare line closes.
        for inside in ["```js", "``` x", "```x```", "~~~", "``"] {
            let body = format!("```\n{inside}\n[[A]]\n``` \t\r\n[[B]]");
            assert_eq!(found(&body), ["[[B]]"], "{inside}");
        }
        // Lines that start with a character of several bytes.
        assert_eq!(found("😀 [[A]]\nế``` [[B]]\n   😀"), ["[[A]]", "[[B]]"]);
    }

    #[test]
    fn code_ends_at_as_many_marks_as_opened_it() {
        for (line, spans) in [
            ("`a` ``b ` c`` `d", &["`a`", "``b ` c``"][..]),
            ("`a``b`", &["`a`", "`b`"]),
            ("``a`", &["``a`"]),
            ("```a``b```", &["```a``b```"]),
            ("``é`👋``", &["``é`👋``"]),
            // Marks alone hold one of them, or more.
            ("``", &[]),
            ("```", &["```"]),
            ("`````` x", &["`````"]),
            ("`````` ``` x", &["`````` ```"]),
        ] {
            let found: Vec<_> = code_spans(line).into_iter().map(|r| &line[r]).collect();
            assert_eq!(found, spans, "{line}");
        }
    }

    #[test]
    fn a_line_of_many_links_is_read_in_time() {
        let full = |s: &str| s.repeat((1 << 20) / s.len());
        let half = |s: &str| s.repeat(1 << 19);
        let mut slow = vec![];
        for (name, text, links) in [
            ("code and links", full("`a`[[x]]"), 131_072),
            ("titles in code", full("`rust` "), 0),
            ("titles in links", full("[[rust x]]\n"), 95_325),
            ("titles in labels", full("[rust](x) "), 0),
            ("marks and text", format!("x{}{}", half("`"), half("a")), 0),
        ] {
            let (tx, rx) = mpsc::channel();
            thread::spawn(move || tx.send((wiki_links(&text).len(), mention(&text, "Rust"))));
            match rx.recv_timeout(Duration::from_secs(10)) {
                Ok(found) => assert_eq!(found, (links, None), "{name}"),
                Err(_) => slow.push(name),
            }
        }
        assert!(slow.is_empty(), "{slow:?}");
    }

    fn first<'a>(body: &'a str, title: &str) -> Option<&'a str> {
        mention(body, title).map(|r| &body[r])
    }

    #[test]
    fn the_first_plain_mention_is_a_whole_phrase() {
        for (body, hit) in [
            ("I like rust.", "rust"),
            ("(Rust)", "Rust"),
            ("RUST, then", "RUST"),
        ] {
            assert_eq!(first(body, "Rust"), Some(hit), "{body}");
        }
        for body in [
            "Rusty",
            "trust",
            "`Rust`",
            "```\nRust\n```",
            "[[Rust]]",
            "[Rust](x)",
            "![Rust](wm-img://a)",
            "[a](https://x.dev/w_(Rust))",
            "https://x.dev/Rust",
        ] {
            assert_eq!(first(body, "Rust"), None, "{body}");
        }
        assert_eq!(mention("`Rust` and rust", "Rust"), Some(11..15));
        assert_eq!(first("use C++ here", "C++"), Some("C++"));
        assert_eq!(first("C+", "C++"), None);
        assert_eq!(mention("un été long", "ÉTÉ"), Some(3..8));
        assert_eq!(first("aaa-aaa aaa", "aaa aaa"), Some("aaa aaa"));
    }

    #[test]
    fn a_mention_is_not_part_of_an_address_or_a_file_name() {
        for name in [
            "me@rust.dev",
            "rust@x.dev",
            "@rust",
            "www.x.dev/Rust",
            "rust.md",
            "x.rust",
            "rust_lang",
            "__init_rust__",
            "my_rust",
            "~/rust",
            "./rust",
            "Rust/Go",
        ] {
            assert_eq!(first(name, "Rust"), None, "{name}");
            // The next real mention is still offered.
            let body = format!("{name} and RUST");
            assert_eq!(first(&body, "Rust"), Some("RUST"), "{body}");
        }
        for body in [
            "I like rust.",
            "rust... then",
            "_rust_",
            "_rust_.",
            "__rust__",
            "a/b, rust",
        ] {
            assert_eq!(first(body, "Rust"), Some("rust"), "{body}");
        }
        for title in [".NET", "plan.md", "a/b_c", "me@x.dev"] {
            let body = format!("see {title}.");
            assert_eq!(first(&body, title), Some(title));
        }
    }

    #[test]
    fn an_address_is_only_looked_for_so_far() {
        // Unclosed `[](` over and over would otherwise read the rest of the line each time.
        let body = format!("[a]({} Rust)", "x".repeat(REACH));
        assert_eq!(first(&body, "Rust"), Some("Rust"));
        let body = format!("{} Rust", "[](".repeat(70_000));
        assert_eq!(first(&body, "Rust"), Some("Rust"));
    }

    #[test]
    fn a_label_is_left_alone_when_its_address_is_too_long_to_read() {
        let long = "x".repeat(REACH);
        for body in [
            format!("[Rust](https://x.dev/{long}) rust"),
            format!("![Rust](data:{long}) rust"),
        ] {
            assert_eq!(mention(&body, "Rust"), Some(body.len() - 4..body.len()));
        }
    }

    #[test]
    fn a_mention_matches_either_unicode_form() {
        let nfc = "Thi\u{1EBF}t k\u{1EBF}";
        let nfd = "Thie\u{302}\u{301}t ke\u{302}\u{301}";
        for (title, text) in [(nfc, nfd), (nfd, nfc), (nfc, nfc), (nfd, nfd)] {
            let body = format!("👋 xem {text}.");
            let want = body.find(text).unwrap();
            assert_eq!(mention(&body, title), Some(want..want + text.len()));
        }
        // Never ending before a mark, in either form, nor starting after a marked letter.
        assert_eq!(first("Cafe\u{301}", "Cafe"), None);
        assert_eq!(first("Café", "Cafe"), None);
        assert_eq!(first("e\u{301}tea", "tea"), None);
        // A letter whose lower case is longer keeps the range exact.
        assert_eq!(first("in İzmir now", "i\u{307}zmir"), Some("İzmir"));
    }

    #[test]
    fn keys_ignore_case_and_spaces() {
        assert_eq!(key(" ÉTÉ "), "été");
        assert_eq!(key("E\u{301}te\u{301}"), "été");
    }

    #[test]
    fn a_link_holds_most_titles() {
        for title in ["C++", "C# notes", " a "] {
            assert!(holds(title), "{title:?}");
        }
        for title in ["", " ", "a [b]", "a|b", "a`b", "a\nb", "a\rb"] {
            assert!(!holds(title), "{title:?}");
        }
    }

    #[test]
    fn an_excerpt_is_one_line_of_about_160_characters() {
        let side = "é".repeat(500);
        let body = format!("first\n{side}[[A]]{side}\nlast");
        let (before, hit, after) = excerpt(&body, wiki_links(&body)[0].clone());
        assert_eq!(hit, "[[A]]");
        assert!(before.starts_with('…') && after.ends_with('…'));
        assert_eq!(
            before.chars().count() + hit.len() + after.chars().count(),
            EXCERPT + 2
        );

        let short = "one\nsee [[A]] here\r\ntwo";
        let (before, _, after) = excerpt(short, wiki_links(short)[0].clone());
        assert_eq!((before.as_str(), after.as_str()), ("see ", " here"));

        let body = format!("[[A]]{side}");
        let (before, _, after) = excerpt(&body, 0..5);
        assert_eq!(before, "");
        assert_eq!(after.chars().count(), EXCERPT - 5 + 1);

        // What one side doesn't need goes to the other.
        let body = format!("{side}[[A]]");
        let (before, _, after) = excerpt(&body, wiki_links(&body)[0].clone());
        assert_eq!(before.chars().count(), EXCERPT - 5 + 1);
        assert_eq!(after, "");
    }
}
