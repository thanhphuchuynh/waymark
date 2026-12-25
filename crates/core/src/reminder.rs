//! When a reminder fires. Occurrences are wall-clock times in the reminder's own
//! zone; nothing time-dependent is stored.

use jiff::{Timestamp, ToSpan, Zoned, civil, tz::TimeZone};
use serde::{Deserialize, Serialize};

use crate::{Error, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Repeat {
    None,
    Daily,
    Weekdays,
    Weekly,
    Monthly,
    Yearly,
}

impl Repeat {
    pub fn parse(s: &str) -> Option<Repeat> {
        Some(match s {
            "none" => Repeat::None,
            "daily" => Repeat::Daily,
            "weekdays" => Repeat::Weekdays,
            "weekly" => Repeat::Weekly,
            "monthly" => Repeat::Monthly,
            "yearly" => Repeat::Yearly,
            _ => return Option::None,
        })
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Repeat::None => "none",
            Repeat::Daily => "daily",
            Repeat::Weekdays => "weekdays",
            Repeat::Weekly => "weekly",
            Repeat::Monthly => "monthly",
            Repeat::Yearly => "yearly",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Reminder {
    /// Changes on every edit, so old Done and Snooze entries stop applying.
    pub r#gen: String,
    /// The first occurrence, `YYYY-MM-DDTHH:MM` in `zone`.
    pub at: String,
    pub zone: String,
    pub repeat: Repeat,
    pub message: Option<String>,
    #[serde(default)]
    pub from_due: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Snooze {
    pub r#gen: String,
    /// Milliseconds since the Unix epoch.
    pub until: i64,
    /// The occurrence key that was snoozed.
    #[serde(default)]
    pub key: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReminderState {
    pub reminder: Reminder,
    /// Occurrence keys of the current gen that are Done.
    pub done: Vec<String>,
    pub snooze: Option<Snooze>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReminderBucket {
    Overdue,
    Today,
    Upcoming,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReminderView {
    pub due_at: Option<i64>,
    pub due_key: Option<String>,
    pub next_at: Option<i64>,
    pub next_key: Option<String>,
    /// Older occurrences that passed without a Done, besides the due one.
    pub missed: u32,
    pub bucket: ReminderBucket,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DueBucket {
    Overdue,
    Today,
    /// 1 to 6 days after today.
    Week,
    Later,
}

pub fn occurrence_key(r#gen: &str, local: &str) -> String {
    format!("{gen}/{local}")
}

const LOCAL: &str = "%Y-%m-%dT%H:%M";

fn parse_local(at: &str) -> Option<civil::DateTime> {
    let dt: civil::DateTime = at.parse().ok()?;
    (dt.strftime(LOCAL).to_string() == at).then_some(dt)
}

/// Checks the time and returns the zone's canonical name (`europe/berlin` is `Europe/Berlin`).
pub fn check_local(at: &str, zone: &str) -> Result<String> {
    parse_local(at)
        .ok_or_else(|| Error::Invalid(format!("`{at}` is not a YYYY-MM-DDTHH:MM time")))?;
    let tz =
        TimeZone::get(zone).map_err(|_| Error::Invalid(format!("unknown time zone `{zone}`")))?;
    Ok(tz.iana_name().unwrap_or(zone).to_string())
}

/// Reads an agent's time as (local, zone). It needs an offset or a zone name; an
/// offset alone is converted to the clock in `here`.
pub fn parse_agent_time(at: &str, here: &str) -> Result<(String, String)> {
    let named = match at.strip_suffix(']') {
        Some(s) => s.split_once('['),
        None => at.split_once(' '),
    };
    let (time, zone) = named.map_or((at, here), |(t, z)| (t, z));
    let local = match time.parse::<Timestamp>() {
        Ok(instant) => {
            let tz = TimeZone::get(zone)
                .map_err(|_| Error::Invalid(format!("unknown time zone `{zone}`")))?;
            instant.to_zoned(tz).strftime(LOCAL).to_string()
        }
        Err(_) if named.is_some() => time.to_string(),
        Err(_) => {
            return Err(Error::Invalid(format!(
                "`{at}` needs an offset (+01:00) or a zone (Europe/Berlin)"
            )));
        }
    };
    let zone = check_local(&local, zone)?;
    Ok((local, zone))
}

/// Wall-clock occurrences from `start`, each counted from `start` so that a
/// clamped month or year doesn't drift.
fn occurrences(start: civil::DateTime, repeat: Repeat) -> impl Iterator<Item = civil::DateTime> {
    // ponytail: walks every occurrence (cap 20 000); jump by whole periods if old daily reminders get slow
    let count = if repeat == Repeat::None { 1 } else { 20_000 };
    (0..count)
        .map_while(move |n: i64| {
            let step = match repeat {
                Repeat::None | Repeat::Daily | Repeat::Weekdays => n.days(),
                Repeat::Weekly => (7 * n).days(),
                Repeat::Monthly => n.months(),
                Repeat::Yearly => n.years(),
            };
            start.checked_add(step).ok()
        })
        .filter(move |d| {
            repeat != Repeat::Weekdays
                || !matches!(
                    d.weekday(),
                    civil::Weekday::Saturday | civil::Weekday::Sunday
                )
        })
}

pub(crate) fn zoned(now: i64, zone: &str) -> Option<Zoned> {
    let tz = TimeZone::get(zone).unwrap_or(TimeZone::UTC);
    Some(Timestamp::from_millisecond(now).ok()?.to_zoned(tz))
}

/// The day `ms` falls on in `here`.
pub(crate) fn date_in(ms: i64, here: &str) -> Option<civil::Date> {
    Some(zoned(ms, here)?.date())
}

/// What the reminder is doing at `now`, or `None` when it is finished or can't be
/// read. `here` is the device's zone, which decides what "today" is.
pub fn reminder_view(s: &ReminderState, now: i64, here: &str) -> Option<ReminderView> {
    let r = &s.reminder;
    let tz = TimeZone::get(&r.zone).ok()?;
    let snooze = s.snooze.as_ref().filter(|z| z.r#gen == r.r#gen);
    let until = snooze.map_or(i64::MIN, |z| z.until);

    let mut due = None; // newest past occurrence, unless it is Done
    let mut snoozed = None; // newest occurrence at or before `until`, unless Done
    let mut next = None;
    let mut undone = 0u32; // past occurrences since the newest Done
    for local in occurrences(parse_local(&r.at)?, r.repeat) {
        let mut at = local
            .to_zoned(tz.clone())
            .ok()?
            .timestamp()
            .as_millisecond();
        let key = occurrence_key(&r.r#gen, &local.strftime(LOCAL).to_string());
        // Snoozed to before its time: it fires at `until` instead.
        if snooze.is_some_and(|z| z.key == key) {
            at = at.min(until);
        }
        if at > now && at > until && next.is_some() {
            break;
        }
        let done = s.done.contains(&key);
        if at <= until {
            snoozed = (!done).then(|| key.clone());
        }
        if at <= now {
            undone = if done { 0 } else { undone + 1 };
            due = (!done).then_some((at, key));
        } else if next.is_none() && !done {
            next = Some((at, key));
        }
    }

    if let Some(key) = snoozed.filter(|_| until > now) {
        due = None;
        // `next` is the snoozed one when it hadn't fired yet: it moves, even to later.
        if next
            .as_ref()
            .is_none_or(|(at, k)| until < *at || snooze.is_some_and(|z| z.key == *k))
        {
            next = Some((until, key));
        }
    }
    if due.is_none() && next.is_none() {
        return None;
    }

    let today = zoned(now, here)?.date();
    let bucket = match &next {
        _ if due.is_some() => ReminderBucket::Overdue,
        Some((at, _)) if zoned(*at, here)?.date() == today => ReminderBucket::Today,
        _ => ReminderBucket::Upcoming,
    };
    let missed = if due.is_some() { undone - 1 } else { 0 };
    let (due_at, due_key) = due.unzip();
    let (next_at, next_key) = next.unzip();
    Some(ReminderView {
        due_at,
        due_key,
        next_at,
        next_key,
        missed,
        bucket,
    })
}

/// The next `n` occurrences after `now` as (ms, key), soonest first, each key once: each
/// is the `next` of the view at the one before it, so Done and Snooze count.
pub fn upcoming(s: &ReminderState, now: i64, here: &str, n: usize) -> Vec<(i64, String)> {
    let mut out: Vec<(i64, String)> = vec![];
    let mut t = now;
    while out.len() < n {
        let Some((at, key)) = reminder_view(s, t, here).and_then(|v| v.next_at.zip(v.next_key))
        else {
            break;
        };
        if at <= t {
            break;
        }
        // A snooze past the next occurrence lists its key twice: one request, at the later time.
        out.retain(|(_, k)| *k != key);
        out.push((at, key));
        t = at;
    }
    out
}

/// A day that exists, written as `YYYY-MM-DD`.
pub(crate) fn parse_date(date: &str) -> Option<civil::Date> {
    date.parse()
        .ok()
        .filter(|d: &civil::Date| d.to_string() == date)
}

/// Where a `YYYY-MM-DD` due date falls, seen from `here`.
pub fn due_bucket(due: &str, now: i64, here: &str) -> Option<DueBucket> {
    let date = parse_date(due)?;
    Some(
        match zoned(now, here)?.date().until(date).ok()?.get_days() {
            ..0 => DueBucket::Overdue,
            0 => DueBucket::Today,
            1..=6 => DueBucket::Week,
            _ => DueBucket::Later,
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::{ToSpan, civil, tz::TimeZone};

    const HOUR: i64 = 3_600_000;
    const BERLIN: &str = "Europe/Berlin";

    fn ms(local: &str, zone: &str) -> i64 {
        local
            .parse::<civil::DateTime>()
            .unwrap()
            .to_zoned(TimeZone::get(zone).unwrap())
            .unwrap()
            .timestamp()
            .as_millisecond()
    }

    fn state(at: &str, zone: &str, repeat: Repeat) -> ReminderState {
        ReminderState {
            reminder: Reminder {
                r#gen: "g".into(),
                at: at.into(),
                zone: zone.into(),
                repeat,
                message: None,
                from_due: false,
            },
            done: vec![],
            snooze: None,
        }
    }

    fn view(s: &ReminderState, now: i64) -> ReminderView {
        reminder_view(s, now, "UTC").unwrap()
    }

    fn key(local: &str) -> Option<String> {
        Some(format!("g/{local}"))
    }

    fn snooze(r#gen: &str, until: i64) -> Option<Snooze> {
        Some(Snooze {
            r#gen: r#gen.into(),
            until,
            key: String::new(),
        })
    }

    /// The first `n` occurrences, found by asking for the next one after each.
    fn walk(s: &ReminderState, n: usize) -> Vec<String> {
        let mut now = ms(&s.reminder.at, &s.reminder.zone) - 400 * 24 * HOUR;
        (0..n)
            .map(|_| {
                let v = view(s, now);
                now = v.next_at.unwrap();
                v.next_key.unwrap()[2..].to_string()
            })
            .collect()
    }

    #[test]
    fn one_off_due_then_finished() {
        let mut s = state("2027-05-10T12:00", "UTC", Repeat::None);
        let at = ms("2027-05-10T12:00", "UTC");
        let v = view(&s, at + HOUR);
        assert_eq!(v.bucket, ReminderBucket::Overdue);
        assert_eq!(v.due_at, Some(at));
        assert_eq!(v.due_key, key("2027-05-10T12:00"));
        assert_eq!((v.next_at, v.missed), (None, 0));
        s.done.push(occurrence_key("g", "2027-05-10T12:00"));
        assert_eq!(reminder_view(&s, at + HOUR, "UTC"), None);
        s.reminder.zone = "Mars/Olympus".into();
        s.done.clear();
        assert_eq!(reminder_view(&s, at + HOUR, "UTC"), None);
    }

    #[test]
    fn weekly_keeps_wall_clock_across_dst() {
        let s = state("2027-03-26T18:00", BERLIN, Repeat::Weekly);
        let v = view(&s, ms("2027-03-27T12:00", BERLIN));
        assert_eq!(v.due_at, Some(ms("2027-03-26T17:00", "UTC")));
        assert_eq!(v.next_at, Some(ms("2027-04-02T16:00", "UTC")));
        assert_eq!(v.next_key, key("2027-04-02T18:00"));
    }

    #[test]
    fn gap_time_moves_forward() {
        let s = state("2027-03-28T02:30", BERLIN, Repeat::None);
        let v = view(&s, ms("2027-03-27T12:00", BERLIN));
        assert_eq!(v.next_at, Some(ms("2027-03-28T01:30", "UTC")));
    }

    #[test]
    fn monthly_31st_clamps_without_drift() {
        let s = state("2027-01-31T09:00", "UTC", Repeat::Monthly);
        assert_eq!(
            walk(&s, 4),
            [
                "2027-01-31T09:00",
                "2027-02-28T09:00",
                "2027-03-31T09:00",
                "2027-04-30T09:00"
            ]
        );
    }

    #[test]
    fn yearly_feb_29() {
        let s = state("2028-02-29T09:00", "UTC", Repeat::Yearly);
        assert_eq!(walk(&s, 2), ["2028-02-29T09:00", "2029-02-28T09:00"]);
    }

    #[test]
    fn weekdays_skip_weekend() {
        let fri = state("2026-12-25T18:00", "UTC", Repeat::Weekdays);
        assert_eq!(walk(&fri, 2), ["2026-12-25T18:00", "2026-12-28T18:00"]);
        let sat = state("2026-12-26T18:00", "UTC", Repeat::Weekdays);
        assert_eq!(walk(&sat, 1), ["2026-12-28T18:00"]);
    }

    #[test]
    fn missed_counts_older_occurrences() {
        let mut s = state("2027-05-10T08:00", "UTC", Repeat::Daily);
        let now = ms("2027-05-15T09:00", "UTC");
        let v = view(&s, now);
        assert_eq!(v.missed, 5);
        assert_eq!(v.due_key, key("2027-05-15T08:00"));
        assert_eq!(v.next_at, Some(ms("2027-05-16T08:00", "UTC")));
        // Done on an older one: only those after it are missed.
        s.done.push(occurrence_key("g", "2027-05-13T08:00"));
        assert_eq!(view(&s, now).missed, 1);
        // Done on the newest: the older ones don't come back.
        s.done.push(occurrence_key("g", "2027-05-15T08:00"));
        let v = view(&s, now);
        assert_eq!((v.due_at, v.missed), (None, 0));
        assert_eq!(v.bucket, ReminderBucket::Upcoming);
    }

    #[test]
    fn next_is_scheduled_while_overdue() {
        let s = state("2027-05-10T08:00", "UTC", Repeat::Weekly);
        let v = view(&s, ms("2027-05-11T08:00", "UTC"));
        assert_eq!(v.bucket, ReminderBucket::Overdue);
        assert_eq!(v.next_key, key("2027-05-17T08:00"));
    }

    #[test]
    fn next_skips_done_occurrences() {
        let now = ms("2027-05-10T07:00", "UTC");
        let mut once = state("2027-05-10T08:00", "UTC", Repeat::None);
        once.done.push(occurrence_key("g", "2027-05-10T08:00"));
        assert_eq!(reminder_view(&once, now, "UTC"), None);

        let mut weekly = state("2027-05-10T08:00", "UTC", Repeat::Weekly);
        weekly.done.push(occurrence_key("g", "2027-05-10T08:00"));
        let v = view(&weekly, now);
        assert_eq!(v.next_key, key("2027-05-17T08:00"));
        assert_eq!(v.next_at, Some(ms("2027-05-17T08:00", "UTC")));
        assert_eq!((v.due_at, v.bucket), (None, ReminderBucket::Upcoming));
    }

    #[test]
    fn snooze_sets_next_and_hides_due() {
        let mut s = state("2027-05-10T12:00", "UTC", Repeat::None);
        let now = ms("2027-05-10T13:00", "UTC");
        let until = now + 600_000;
        s.snooze = snooze("g", until);
        let v = view(&s, now);
        assert_eq!((v.due_at, v.due_key.clone(), v.missed), (None, None, 0));
        assert_eq!(v.next_at, Some(until));
        assert_eq!(v.next_key, key("2027-05-10T12:00"));
        assert_eq!(v.bucket, ReminderBucket::Today);
    }

    #[test]
    fn snooze_ignored_for_old_gen_or_done() {
        let mut s = state("2027-05-10T12:00", "UTC", Repeat::Daily);
        let now = ms("2027-05-10T13:00", "UTC");
        let plain = view(&s, now);
        s.snooze = snooze("old", now + 600_000);
        assert_eq!(view(&s, now), plain);
        s.done.push(occurrence_key("g", "2027-05-10T12:00"));
        s.snooze = None;
        let plain = view(&s, now);
        s.snooze = snooze("g", now + 600_000);
        assert_eq!(view(&s, now), plain);
    }

    #[test]
    fn expired_snooze_is_due_again() {
        let mut s = state("2027-05-10T12:00", "UTC", Repeat::None);
        let now = ms("2027-05-10T13:00", "UTC");
        s.snooze = snooze("g", now - 60_000);
        let v = view(&s, now);
        assert_eq!(v.bucket, ReminderBucket::Overdue);
        assert_eq!((v.due_key, v.next_at), (key("2027-05-10T12:00"), None));
    }

    #[test]
    fn today_uses_here_zone() {
        let s = state("2027-05-10T23:30", "UTC", Repeat::None);
        let now = ms("2027-05-10T12:00", "UTC");
        let bucket = |here| reminder_view(&s, now, here).unwrap().bucket;
        assert_eq!(bucket("UTC"), ReminderBucket::Today);
        assert_eq!(bucket("Asia/Tokyo"), ReminderBucket::Upcoming);
    }

    #[test]
    fn due_buckets() {
        let now = ms("2026-12-24T12:00", "UTC");
        let today = civil::date(2026, 12, 24);
        let bucket = |days: i32| {
            let day = today.checked_add(days.days()).unwrap().to_string();
            due_bucket(&day, now, "UTC")
        };
        assert_eq!(bucket(-1), Some(DueBucket::Overdue));
        assert_eq!(bucket(0), Some(DueBucket::Today));
        assert_eq!(bucket(1), Some(DueBucket::Week));
        assert_eq!(bucket(6), Some(DueBucket::Week));
        assert_eq!(bucket(7), Some(DueBucket::Later));
        for bad in ["soon", "2026-13-01", "2026-12-24T18:00", ""] {
            assert_eq!(due_bucket(bad, now, "UTC"), None, "{bad}");
        }
    }

    #[test]
    fn agent_time_forms() {
        let parse = |at| parse_agent_time(at, BERLIN).unwrap();
        let pair = |local: &str, zone: &str| (local.to_string(), zone.to_string());
        assert_eq!(
            parse("2026-12-26T18:00+01:00"),
            pair("2026-12-26T18:00", BERLIN)
        );
        // Another offset is converted to the local clock here.
        assert_eq!(parse("2026-12-26T18:00Z"), pair("2026-12-26T19:00", BERLIN));
        let ny = pair("2026-12-26T18:00", "America/New_York");
        assert_eq!(parse("2026-12-26T18:00[America/New_York]"), ny);
        assert_eq!(parse("2026-12-26T18:00 America/New_York"), ny);
        assert_eq!(parse("2026-12-26T18:00-05:00[America/New_York]"), ny);
        for bad in [
            "2026-12-26T18:00",
            "2026-12-26 Europe/Berlin",
            "2026-12-26T18:00 Mars/Olympus",
            "tomorrow",
        ] {
            assert!(parse_agent_time(bad, BERLIN).is_err(), "{bad}");
        }
    }

    #[test]
    fn local_times_and_names() {
        assert!(check_local("2026-12-26T18:00", BERLIN).is_ok());
        assert!(check_local("2026-12-26", BERLIN).is_err());
        assert!(check_local("2026-12-26T18:00", "Nowhere").is_err());
        assert_eq!(Repeat::parse("weekdays"), Some(Repeat::Weekdays));
        assert_eq!(Repeat::parse("hourly"), None);
        let s = state("2026-12-26T18:00", BERLIN, Repeat::None);
        let json = serde_json::to_value(&s.reminder).unwrap();
        assert_eq!(json["gen"], "g");
        assert_eq!(json["repeat"], "none");
        assert_eq!(json["fromDue"], false);
    }

    #[test]
    fn upcoming_walks_the_next_occurrences() {
        let mut s = state("2027-05-10T08:00", "UTC", Repeat::Daily);
        let now = ms("2027-05-11T09:00", "UTC");
        let keys = |s: &ReminderState, n| -> Vec<String> {
            upcoming(s, now, "UTC", n)
                .into_iter()
                .map(|(_, k)| k[2..].to_string())
                .collect()
        };
        assert_eq!(
            keys(&s, 3),
            ["2027-05-12T08:00", "2027-05-13T08:00", "2027-05-14T08:00"]
        );
        assert_eq!(
            upcoming(&s, now, "UTC", 1)[0].0,
            ms("2027-05-12T08:00", "UTC")
        );
        s.done.push(occurrence_key("g", "2027-05-12T08:00"));
        assert_eq!(keys(&s, 2), ["2027-05-13T08:00", "2027-05-14T08:00"]);
        // Snoozed to 10:00 today: that one first, then the rest.
        s.snooze = Some(Snooze {
            r#gen: "g".into(),
            until: ms("2027-05-11T10:00", "UTC"),
            key: "g/2027-05-11T08:00".into(),
        });
        assert_eq!(keys(&s, 2), ["2027-05-11T08:00", "2027-05-13T08:00"]);
        // Snoozed past the next one (review M5): each key is listed once, at its last time,
        // since each key is one notification request.
        s.snooze = Some(Snooze {
            r#gen: "g".into(),
            until: ms("2027-05-13T09:00", "UTC"),
            key: "g/2027-05-11T08:00".into(),
        });
        let got = upcoming(&s, now, "UTC", 3);
        assert_eq!(
            got[0],
            (ms("2027-05-13T09:00", "UTC"), "g/2027-05-13T08:00".into())
        );
        assert_eq!(got[1].1, "g/2027-05-14T08:00");
        let once = state("2027-05-12T08:00", "UTC", Repeat::None);
        assert_eq!(keys(&once, 8), ["2027-05-12T08:00"]);
    }
}
