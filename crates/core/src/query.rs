use crate::Status;

/// `due:`, on the note's due date.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DueFilter {
    Overdue,
    Today,
    /// The 6 days after today.
    Week,
    Any,
    None,
}

/// `remind:`, on the note's reminder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemindFilter {
    Overdue,
    Today,
    Upcoming,
    Any,
}

impl DueFilter {
    fn parse(s: &str) -> Option<DueFilter> {
        Some(match s {
            "overdue" => DueFilter::Overdue,
            "today" => DueFilter::Today,
            "week" => DueFilter::Week,
            "any" => DueFilter::Any,
            "none" => DueFilter::None,
            _ => return Option::None,
        })
    }
}

impl RemindFilter {
    fn parse(s: &str) -> Option<RemindFilter> {
        Some(match s {
            "overdue" => RemindFilter::Overdue,
            "today" => RemindFilter::Today,
            "upcoming" => RemindFilter::Upcoming,
            "any" => RemindFilter::Any,
            _ => return None,
        })
    }
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct Query {
    pub terms: Vec<String>,
    pub phrases: Vec<String>,
    pub excluded: Vec<String>,
    pub title_terms: Vec<String>,
    pub book: Option<String>,
    pub tags: Vec<String>,
    pub status: Option<Status>,
    pub due: Option<DueFilter>,
    pub remind: Option<RemindFilter>,
    /// `template:yes`: search the templates, which are otherwise left out.
    pub template: bool,
}

/// Reads a quoted string starting after the opening quote; an unclosed quote runs to the end.
fn read_quoted(chars: &[char], i: &mut usize) -> String {
    let start = *i;
    while *i < chars.len() && chars[*i] != '"' {
        *i += 1;
    }
    let s: String = chars[start..*i].iter().collect();
    *i += 1; // skip closing quote (or step past the end)
    s
}

fn read_word(chars: &[char], i: &mut usize) -> String {
    let start = *i;
    while *i < chars.len() && !chars[*i].is_whitespace() {
        // `key:"quoted value"` keeps the quoted part with the key.
        if chars[*i] == ':' && chars.get(*i + 1) == Some(&'"') {
            let key: String = chars[start..=*i].iter().collect();
            *i += 2;
            return key + &read_quoted(chars, i);
        }
        *i += 1;
    }
    chars[start..*i].iter().collect()
}

/// Parses a search box query. Never fails: anything it doesn't understand is ignored or searched as text.
pub fn parse_query(input: &str) -> Query {
    let chars: Vec<char> = input.chars().collect();
    let mut q = Query::default();
    let mut i = 0;
    while i < chars.len() {
        if chars[i].is_whitespace() {
            i += 1;
            continue;
        }
        let neg = chars[i] == '-';
        if neg {
            i += 1;
        }
        if chars.get(i) == Some(&'"') {
            i += 1;
            let p = read_quoted(&chars, &mut i).trim().to_string();
            if !p.is_empty() {
                if neg {
                    q.excluded.push(p)
                } else {
                    q.phrases.push(p)
                }
            }
            continue;
        }
        let word = read_word(&chars, &mut i);
        let (key, val) = match word.split_once(':') {
            Some((k, v))
                if [
                    "book", "tag", "status", "title", "due", "remind", "template",
                ]
                .contains(&k.to_ascii_lowercase().as_str()) =>
            {
                (Some(k.to_ascii_lowercase()), v.trim().to_string())
            }
            _ => (None, word.trim().to_string()),
        };
        if val.is_empty() {
            continue;
        }
        match key.as_deref() {
            Some("book") => q.book = Some(val.to_lowercase()),
            Some("tag") => q.tags.push(val.to_lowercase()),
            Some("status") => q.status = Status::parse(&val.to_lowercase()).or(q.status),
            Some("title") => q.title_terms.push(val),
            Some("due") => q.due = DueFilter::parse(&val.to_lowercase()).or(q.due),
            Some("remind") => q.remind = RemindFilter::parse(&val.to_lowercase()).or(q.remind),
            Some("template") => q.template |= val.eq_ignore_ascii_case("yes"),
            _ if neg => q.excluded.push(val),
            _ => q.terms.push(val),
        }
    }
    q
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_template_yes() {
        let q = parse_query("template:yes bug");
        assert!(q.template);
        assert_eq!(q.terms, ["bug"]);
        for s in ["template:no", "template:"] {
            let q = parse_query(s);
            assert!(!q.template && q.terms.is_empty(), "{s}");
        }
    }
}
