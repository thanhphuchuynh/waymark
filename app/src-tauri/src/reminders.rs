//! Posts a system notification when a reminder falls due; a click on it opens the note.
//! Done and Snooze stay in the app's list.

use std::collections::{BTreeMap, HashSet};
use std::time::Duration;

use jiff::civil::Date;
use tauri::{AppHandle, Emitter, Manager, Runtime};
use tauri_plugin_notification::{ActionPerformed, NotificationExt};
use waymark_core::{DueBucket, NoteSummary, ReminderView};

use crate::commands::VaultState;

/// Where notifications go; tests use a fake.
trait Notify {
    fn post(&self, title: &str, body: &str, note: Option<&str>);
}

const NOTE_ID: &str = "noteId";

/// The note a clicked notification was posted for; the launch summary has none.
fn note_of(performed: &ActionPerformed) -> Option<String> {
    let id = performed.notification()?.extra().get(NOTE_ID)?;
    id.as_str().map(String::from)
}

impl<R: Runtime> Notify for AppHandle<R> {
    fn post(&self, title: &str, body: &str, note: Option<&str>) {
        let mut n = self.notification().builder().title(title).body(body);
        if let Some(id) = note {
            n = n.extra(NOTE_ID, id);
        }
        if let Err(e) = n.show() {
            eprintln!("waymark: could not post a notification: {e}");
        }
    }
}

/// The due occurrences not in `seen` yet, which are added to it.
fn due_to_notify(notes: &[NoteSummary], seen: &mut HashSet<String>) -> Vec<(NoteSummary, String)> {
    let mut new = vec![];
    for n in notes {
        let Some(r) = &n.reminder else { continue };
        // A delivered occurrence that is ahead again was snoozed: it fires once more.
        if let Some(next) = &r.next_key {
            seen.remove(next);
        }
        if let Some(key) = r.due_key.as_ref().filter(|k| seen.insert((*k).clone())) {
            new.push((n.clone(), key.clone()));
        }
    }
    new
}

fn launch_summary(notes: &[NoteSummary]) -> Option<String> {
    let overdue = notes
        .iter()
        .filter(|n| n.reminder.as_ref().is_some_and(|r| r.due_key.is_some()))
        .count();
    match overdue {
        0 => None,
        1 => Some("1 reminder is overdue".into()),
        n => Some(format!("{n} reminders are overdue")),
    }
}

/// At launch, what is already due gets one summary; after that each occurrence gets its own.
/// That is also why a restart can't repeat one, without storing what was delivered.
fn tick(notes: &[NoteSummary], seen: &mut HashSet<String>, launch: bool, out: &impl Notify) {
    let due = due_to_notify(notes, seen);
    if launch {
        if let Some(summary) = launch_summary(notes) {
            out.post("Waymark", &summary, None);
        }
        return;
    }
    for (n, _) in due {
        let title = match n.meta.title.as_str() {
            "" => "Untitled",
            t => t,
        };
        // A locked note says nothing on the lock screen, its reminder's message included.
        let body = match n.meta.reminder.and_then(|r| r.message) {
            _ if n.meta.locked => "Locked note".into(),
            Some(message) => message,
            None => n.snippet.chars().take(80).collect(),
        };
        out.post(title, &body, Some(&n.meta.id));
    }
}

/// The part of the lists that moves with the clock: the day, and each note's reminder and due state.
type Shown = (
    Date,
    BTreeMap<String, (Option<ReminderView>, Option<DueBucket>)>,
);

/// Whether `Shown` differs from the last check. Refreshing the UI when nothing did would
/// throw away what is being typed into a notebook name.
fn changed(last: &mut Option<Shown>, notes: &[NoteSummary], today: Date) -> bool {
    let states = notes
        .iter()
        .filter(|n| n.reminder.is_some() || n.due_bucket.is_some())
        .map(|n| (n.meta.id.clone(), (n.reminder.clone(), n.due_bucket)))
        .collect();
    let now = (today, states);
    let differs = last.as_ref().is_some_and(|l| *l != now);
    *last = Some(now);
    differs
}

/// Checks once a minute for the life of the process. Needs the vault to be managed.
pub fn start<R: Runtime>(app: AppHandle<R>) {
    // Before the first post: the plugin only reports clicks on notifications shown after this.
    let handle = app.clone();
    let listening = app.notification().on_action(move |performed| {
        crate::show_main(&handle);
        if let Some(id) = note_of(performed) {
            let _ = handle.emit("waymark://open-note", id);
        }
    });
    if let Err(e) = listening {
        eprintln!("waymark: clicks on notifications won't be seen: {e}");
    }
    std::thread::spawn(move || {
        let (mut seen, mut launch) = (HashSet::new(), true);
        let mut last = None;
        loop {
            let notes = {
                let vault = app.state::<VaultState>();
                let mut v = vault.lock().unwrap_or_else(|p| p.into_inner());
                // Read every time: the device may have moved to another zone.
                if let Ok(zone) = iana_time_zone::get_timezone() {
                    let _ = v.set_time_zone(&zone); // an unknown name keeps the last zone
                }
                v.list_notes(&Default::default())
            };
            match notes {
                Ok(notes) => {
                    tick(&notes, &mut seen, launch, &app);
                    launch = false;
                    if changed(&mut last, &notes, jiff::Zoned::now().date()) {
                        let _ = app.emit("waymark://synced", ());
                    }
                }
                Err(e) => eprintln!("waymark: could not check reminders: {e}"),
            }
            std::thread::sleep(Duration::from_secs(60));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use waymark_core::{Repeat, Vault};

    #[derive(Default)]
    struct Fake(RefCell<Vec<(String, String, Option<String>)>>);

    impl Notify for Fake {
        fn post(&self, title: &str, body: &str, note: Option<&str>) {
            let note = note.map(String::from);
            self.0.borrow_mut().push((title.into(), body.into(), note));
        }
    }

    const MINUTE: i64 = 60_000;
    /// 2027-05-10T12:00Z
    const NOON: i64 = 1_809_950_400_000;

    fn vault(times: &[&str]) -> (tempfile::TempDir, Vault, Vec<String>) {
        let dir = tempfile::tempdir().unwrap();
        let mut v = Vault::open(dir.path()).unwrap();
        v.set_time_zone("UTC").unwrap();
        v.set_now_for_tests(Some(NOON));
        let ids = times
            .iter()
            .map(|at| {
                let id = v.create_note(None).unwrap().id;
                v.set_reminder(&id, at, "UTC", Repeat::None, None).unwrap();
                id
            })
            .collect();
        (dir, v, ids)
    }

    fn live(v: &Vault) -> Vec<NoteSummary> {
        v.list_notes(&Default::default()).unwrap()
    }

    #[test]
    fn new_due_key_notifies_once() {
        let (_dir, mut v, _) = vault(&["2027-05-10T12:01"]);
        let mut seen = HashSet::new();
        assert!(due_to_notify(&live(&v), &mut seen).is_empty());
        v.set_now_for_tests(Some(NOON + 2 * MINUTE));
        let due = due_to_notify(&live(&v), &mut seen);
        assert_eq!(due.len(), 1);
        assert!(due[0].1.ends_with("/2027-05-10T12:01"));
        assert!(due_to_notify(&live(&v), &mut seen).is_empty());
    }

    #[test]
    fn launch_summary_counts_overdue() {
        let past = "2027-05-10T11:00";
        let later = "2027-05-10T13:00";
        let summary = |times: &[&str]| launch_summary(&live(&vault(times).1));
        assert_eq!(
            summary(&[past, past, later]).as_deref(),
            Some("2 reminders are overdue")
        );
        assert_eq!(summary(&[past]).as_deref(), Some("1 reminder is overdue"));
        assert_eq!(summary(&[later]), None);
    }

    #[test]
    fn seeded_keys_do_not_notify() {
        // What a restart sees: the reminder was due (and maybe already posted) before.
        let (_dir, v, _) = vault(&["2027-05-10T11:00"]);
        let (mut seen, out) = (HashSet::new(), Fake::default());
        tick(&live(&v), &mut seen, true, &out);
        tick(&live(&v), &mut seen, false, &out);
        assert_eq!(
            *out.0.borrow(),
            [(
                "Waymark".to_string(),
                "1 reminder is overdue".to_string(),
                None
            )]
        );
    }

    #[test]
    fn posts_title_and_message_or_snippet() {
        let (_dir, mut v, ids) = vault(&["2027-05-10T12:01", "2027-05-10T12:01"]);
        v.set_title(&ids[0], "Bins").unwrap();
        v.set_reminder(
            &ids[0],
            "2027-05-10T12:01",
            "UTC",
            Repeat::None,
            Some("Out!"),
        )
        .unwrap();
        let body = "x".repeat(100);
        v.apply_edit(
            &ids[1],
            &[waymark_core::TextChange {
                from: 0,
                to: 0,
                insert: body,
            }],
        )
        .unwrap();
        let (mut seen, out) = (HashSet::new(), Fake::default());
        tick(&live(&v), &mut seen, true, &out);
        v.set_now_for_tests(Some(NOON + 2 * MINUTE));
        tick(&live(&v), &mut seen, false, &out);
        let mut posted = out.0.take();
        posted.sort();
        assert_eq!(
            posted,
            [
                ("Bins".to_string(), "Out!".to_string(), Some(ids[0].clone())),
                ("Untitled".to_string(), "x".repeat(80), Some(ids[1].clone())),
            ]
        );
    }

    #[test]
    fn a_snoozed_reminder_notifies_again() {
        let (_dir, mut v, ids) = vault(&["2027-05-10T12:01"]);
        let (mut seen, out) = (HashSet::new(), Fake::default());
        tick(&live(&v), &mut seen, true, &out);
        v.set_now_for_tests(Some(NOON + 2 * MINUTE));
        tick(&live(&v), &mut seen, false, &out);
        v.snooze_reminder(&ids[0], NOON + 10 * MINUTE).unwrap();
        tick(&live(&v), &mut seen, false, &out);
        v.set_now_for_tests(Some(NOON + 11 * MINUTE));
        tick(&live(&v), &mut seen, false, &out);
        tick(&live(&v), &mut seen, false, &out);
        assert_eq!(out.0.borrow().len(), 2);
    }

    #[test]
    fn refreshes_only_when_what_is_shown_changes() {
        let (_dir, mut v, ids) = vault(&["2027-05-10T12:01", "2027-05-10T13:00"]);
        let monday = jiff::civil::date(2027, 5, 10);
        let mut last = None;
        let mut check = |v: &Vault, day| changed(&mut last, &live(v), day);
        assert!(!check(&v, monday), "the UI has just loaded");
        assert!(!check(&v, monday));
        // Neither a new plain note nor a reordered list is a reminder change.
        v.create_note(None).unwrap();
        v.set_title(&ids[0], "Bins").unwrap();
        assert!(!check(&v, monday));
        v.set_now_for_tests(Some(NOON + 2 * MINUTE));
        assert!(check(&v, monday), "a reminder became overdue");
        assert!(!check(&v, monday));
        assert!(check(&v, monday.tomorrow().unwrap()), "a new day");
    }

    #[test]
    fn a_click_names_the_note_it_was_posted_for() {
        // The shape the plugin sends back on desktop.
        let clicked = |notification: serde_json::Value| {
            let performed = serde_json::from_value(serde_json::json!({
                "actionId": "tap",
                "inputValue": null,
                "notification": notification,
            }));
            note_of(&performed.unwrap())
        };
        assert_eq!(
            clicked(serde_json::json!({ "id": 7, "extra": { "noteId": "n1" } })).as_deref(),
            Some("n1")
        );
        // The launch summary is about no one note.
        assert_eq!(clicked(serde_json::json!({ "id": 7, "extra": {} })), None);
        assert_eq!(clicked(serde_json::Value::Null), None);
    }

    #[test]
    fn locked_reminder_body_says_locked_note() {
        let (_dir, mut v, ids) = vault(&["2027-05-10T12:01"]);
        v.set_title(&ids[0], "Bank").unwrap();
        let message = Some("the code is 4711");
        v.set_reminder(&ids[0], "2027-05-10T12:01", "UTC", Repeat::None, message)
            .unwrap();
        v.set_up_lock("password1", None, None).unwrap();
        v.lock_note(&ids[0]).unwrap();
        v.lock_now().unwrap();
        let (mut seen, out) = (HashSet::new(), Fake::default());
        tick(&live(&v), &mut seen, true, &out);
        v.set_now_for_tests(Some(NOON + 2 * MINUTE));
        tick(&live(&v), &mut seen, false, &out);
        let id = Some(ids[0].clone());
        assert_eq!(
            *out.0.borrow(),
            [("Bank".to_string(), "Locked note".to_string(), id)]
        );
    }
}
