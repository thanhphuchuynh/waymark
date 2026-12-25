//! `[[title]]` links between notes, found the way the Mac styler finds them.

use std::ops::Range;

use unicode_normalization::UnicodeNormalization;

/// The characters an excerpt aims for.
const EXCERPT: usize = 160;

/// Where the `[[…]]` links are (bytes, brackets included), outside code spans and fenced code.
pub(crate) fn wiki_links(body: &str) -> Vec<Range<usize>> {
    let mut out = vec![];
    // The open fence's character and length.
    let mut fence: Option<(u8, usize)> = None;
    let mut start = 0;
    for line in body.split_inclusive('\n') {
        let at = start;
        start += line.len();
        let line = line.trim_end_matches(['\n', '\r']);
        let indent = line.len() - line.trim_start_matches(' ').len();
        let marker = line.as_bytes().get(indent).copied().unwrap_or(0);
        let run = run_of(&line.as_bytes()[indent..], marker);
        if indent <= 3 && run >= 3 && matches!(marker, b'`' | b'~') {
            match fence {
                None => fence = Some((marker, run)),
                Some((c, n)) if c == marker && run >= n => fence = None,
                Some(_) => {}
            }
            continue;
        }
        if fence.is_some() {
            continue;
        }
        let code = code_spans(line);
        let mut i = 0;
        while let Some(open) = line[i..].find("[[").map(|p| i + p) {
            let inner = &line[open + 2..];
            match inner.find(['[', ']']) {
                Some(n) if n > 0 && inner[n..].starts_with("]]") => {
                    i = open + n + 4;
                    if !code.iter().any(|c| c.start < i && open < c.end) {
                        out.push(at + open..at + i);
                    }
                }
                _ => i = open + 1,
            }
        }
    }
    out
}

fn run_of(s: &[u8], c: u8) -> usize {
    s.iter().take_while(|&&b| b == c).count()
}

/// Inline code, as the styler's ``(`+)(.+?)\1``.
fn code_spans(line: &str) -> Vec<Range<usize>> {
    let (mut out, mut i) = (vec![], 0);
    while let Some(open) = line[i..].find('`').map(|p| i + p) {
        let run = run_of(&line.as_bytes()[open..], b'`');
        // The longest opening run that closes, with something in between.
        let end = (1..=run).rev().find_map(|k| {
            let mut from = open + k;
            from += line[from..].chars().next()?.len_utf8();
            let close = line[from..].find(&"`".repeat(k))?;
            Some(from + close + k)
        });
        match end {
            Some(end) => {
                out.push(open..end);
                i = end;
            }
            None => i = open + 1,
        }
    }
    out
}

/// What a title and a link to it are compared by. NFC: a title from a Mac file name may be
/// decomposed, while the link to it is typed composed.
pub(crate) fn key(title: &str) -> String {
    title.trim().nfc().collect::<String>().to_lowercase()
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
    fn keys_ignore_case_and_spaces() {
        assert_eq!(key(" ÉTÉ "), "été");
        assert_eq!(key("E\u{301}te\u{301}"), "été");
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
