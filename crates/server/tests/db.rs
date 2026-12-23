use std::process::Command;

use waymark_server::config::Config;
use waymark_server::db::{Db, Error};

fn open() -> (tempfile::TempDir, Db) {
    let dir = tempfile::tempdir().unwrap();
    let db = Db::open(dir.path()).unwrap();
    (dir, db)
}

fn sql(dir: &tempfile::TempDir) -> rusqlite::Connection {
    rusqlite::Connection::open(dir.path().join("waymark.db")).unwrap()
}

fn count(c: &rusqlite::Connection, query: &str) -> i64 {
    c.query_row(query, [], |r| r.get(0)).unwrap()
}

fn config(vars: &[(&str, &str)]) -> Result<Config, String> {
    Config::from_vars(|k| vars.iter().find(|v| v.0 == k).map(|v| v.1.to_string()))
}

fn assert_code(code: &str) {
    assert_eq!(code.len(), 9, "{code}");
    assert_eq!(&code[4..5], "-");
    assert!(
        code.replace('-', "")
            .chars()
            .all(|c| "0123456789ABCDEFGHJKMNPQRSTVWXYZ".contains(c))
    );
}

#[test]
fn add_user_returns_a_code_and_lists_unset_user() {
    let (dir, db) = open();
    let code = db.add_user("me").unwrap();
    assert_code(&code);

    let users = db.list_users().unwrap();
    assert_eq!(users.len(), 1);
    assert_eq!(users[0].name, "me");
    assert_eq!(users[0].devices, 0);
    assert!(!users[0].set_up);
    assert!(users[0].created_at > 0);

    // Only a hash of the code is stored, and it expires in 7 days.
    let (hash, expires): (Vec<u8>, i64) = sql(&dir)
        .query_row(
            "SELECT setup_code_hash, setup_code_expires FROM users",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(hash.len(), 32);
    assert_eq!(expires, users[0].created_at + 7 * 24 * 3600);
    for f in std::fs::read_dir(dir.path()).unwrap() {
        let bytes = std::fs::read(f.unwrap().path()).unwrap();
        for plain in [code.clone(), code.replace('-', "")] {
            assert!(!bytes.windows(plain.len()).any(|w| w == plain.as_bytes()));
        }
    }
}

#[test]
fn duplicate_or_bad_names_are_refused() {
    let (_dir, db) = open();
    db.add_user("me").unwrap();
    assert!(matches!(db.add_user("me"), Err(Error::Exists)));
    let long = "a".repeat(33);
    for bad in ["Me", "", long.as_str(), "a/b", "..", "é", "a b"] {
        assert!(matches!(db.add_user(bad), Err(Error::BadName)), "{bad:?}");
    }
    db.add_user(&"a".repeat(32)).unwrap();
    db.add_user("a_b-9").unwrap();
    assert_eq!(db.list_users().unwrap().len(), 3);
}

#[test]
fn remove_user_deletes_its_files() {
    let (dir, db) = open();
    db.add_user("me").unwrap();
    db.add_user("other").unwrap();
    let id = db.list_users().unwrap()[0].id;
    let files = dir.path().join("users").join(id.to_string());
    std::fs::create_dir_all(files.join("blobs")).unwrap();
    std::fs::write(files.join("blobs/x.bin"), b"x").unwrap();
    let c = sql(&dir);
    c.execute(
        "INSERT INTO devices VALUES ('d', ?1, 'mac', x'00', 0, 0)",
        [id],
    )
    .unwrap();

    db.remove_user("me").unwrap();
    assert!(!files.exists());
    // Renamed aside under the lock, then deleted: nothing left in `users/`.
    let left: Vec<_> = std::fs::read_dir(dir.path().join("users"))
        .unwrap()
        .collect();
    assert!(left.is_empty(), "{left:?}");
    assert_eq!(count(&c, "SELECT count(*) FROM devices"), 0);
    assert_eq!(db.list_users().unwrap()[0].name, "other");
    assert!(matches!(db.remove_user("me"), Err(Error::NoUser)));

    // Ids are never reused: a new user can't inherit an old one's folder.
    db.remove_user("other").unwrap();
    db.add_user("new").unwrap();
    assert!(db.list_users().unwrap()[0].id > id + 1);
}

#[test]
fn reset_login_gives_a_new_code_and_clears_only_that_users_lockout() {
    let (dir, db) = open();
    let first = db.add_user("a_b").unwrap();
    let c = sql(&dir);
    let hash = || -> Vec<u8> {
        c.query_row("SELECT setup_code_hash FROM users", [], |r| r.get(0))
            .unwrap()
    };
    let before = hash();
    c.execute_batch(
        "UPDATE users SET auth_hash = x'01', setup_code_expires = 0;
         INSERT INTO failures VALUES ('user:a_b', 1), ('pair:a_b:::1', 1),
             ('user:axb', 1), ('pair:axb:1.2.3.4', 1), ('ip:1.2.3.4', 1);",
    )
    .unwrap();

    let second = db.reset_login("a_b").unwrap();
    assert_code(&second);
    assert_ne!(first, second);
    assert_ne!(before, hash());
    assert!(count(&c, "SELECT setup_code_expires FROM users") > 0);
    assert_eq!(count(&c, "SELECT count(*) FROM failures"), 3);
    assert!(db.list_users().unwrap()[0].set_up, "password is kept");
    assert!(matches!(db.reset_login("nobody"), Err(Error::NoUser)));
}

#[test]
fn revoke_devices_counts_and_keeps_other_users() {
    let (dir, db) = open();
    db.add_user("me").unwrap();
    db.add_user("other").unwrap();
    let users = db.list_users().unwrap();
    sql(&dir)
        .execute(
            "INSERT INTO devices VALUES ('a', ?1, 'mac', x'01', 0, 0),
                 ('b', ?1, 'phone', x'02', 0, 0), ('a', ?2, 'mac', x'03', 0, 0)",
            [users[0].id, users[1].id],
        )
        .unwrap();
    assert_eq!(db.list_users().unwrap()[0].devices, 2);
    assert_eq!(db.revoke_devices("me").unwrap(), 2);
    assert_eq!(db.list_users().unwrap()[0].devices, 0);
    assert_eq!(db.list_users().unwrap()[1].devices, 1);
    assert!(matches!(db.revoke_devices("nobody"), Err(Error::NoUser)));
}

#[test]
fn server_secret_is_created_once() {
    let (dir, db) = open();
    let secret = db.server_secret();
    assert_ne!(secret, [0; 32]);
    assert_eq!(Db::open(dir.path()).unwrap().server_secret(), secret);
    assert_eq!(count(&sql(&dir), "SELECT count(*) FROM server_secret"), 1);
}

#[test]
fn config_refuses_plain_http_without_behind_proxy() {
    for vars in [
        &[][..],
        &[("WAYMARK_BEHIND_PROXY", "0")],
        &[("WAYMARK_DOMAIN", "")],
    ] {
        let err = config(vars).unwrap_err();
        assert!(err.contains("WAYMARK_BEHIND_PROXY"), "{err}");
    }
}

#[test]
fn proxy_mode_binds_to_loopback_by_default() {
    let c = config(&[("WAYMARK_BEHIND_PROXY", "1")]).unwrap();
    assert!(c.behind_proxy);
    assert_eq!(c.bind.to_string(), "127.0.0.1");
    assert_eq!(c.data_dir.to_str(), Some("/data"));
    assert_eq!((c.port, c.max_file_mb, c.quota_gb), (8080, 512, None));
    assert_eq!((c.domain, c.trusted_proxy), (None, None));

    let c = config(&[("WAYMARK_DOMAIN", "notes.example.com")]).unwrap();
    assert_eq!(c.bind.to_string(), "0.0.0.0");
}

#[test]
fn config_reads_every_variable_and_refuses_bad_values() {
    let c = config(&[
        ("WAYMARK_BEHIND_PROXY", "1"),
        ("WAYMARK_DATA_DIR", "/tmp/w"),
        ("WAYMARK_PORT", "9000"),
        ("WAYMARK_TRUSTED_PROXY", "172.17.0.1"),
        ("WAYMARK_BIND", "::"),
        ("WAYMARK_MAX_FILE_MB", "10"),
        ("WAYMARK_QUOTA_GB", "5"),
    ])
    .unwrap();
    assert_eq!(c.data_dir.to_str(), Some("/tmp/w"));
    assert_eq!((c.port, c.max_file_mb, c.quota_gb), (9000, 10, Some(5)));
    assert_eq!(c.trusted_proxy.unwrap().to_string(), "172.17.0.1");
    assert_eq!(c.bind.to_string(), "::");

    for name in [
        "WAYMARK_PORT",
        "WAYMARK_TRUSTED_PROXY",
        "WAYMARK_BIND",
        "WAYMARK_MAX_FILE_MB",
        "WAYMARK_QUOTA_GB",
    ] {
        let err = config(&[("WAYMARK_BEHIND_PROXY", "1"), (name, "nope")]).unwrap_err();
        assert!(err.contains(name), "{err}");
    }
}

#[test]
fn cli_remove_user_needs_yes() {
    let dir = tempfile::tempdir().unwrap();
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_waymark-server"))
            .args(args)
            .env_clear()
            .env("WAYMARK_DATA_DIR", dir.path())
            .output()
            .unwrap()
    };
    assert!(run(&["add-user", "me"]).status.success());
    let dry = run(&["remove-user", "me"]);
    assert_eq!(dry.status.code(), Some(1));
    let said = String::from_utf8_lossy(&dry.stdout).into_owned();
    assert!(said.contains("me") && said.contains("--yes"), "{said}");
    assert!(String::from_utf8_lossy(&run(&["list-users"]).stdout).contains("me"));
    assert!(run(&["remove-user", "me", "--yes"]).status.success());
    let left = run(&["list-users"]).stdout;
    assert!(
        !String::from_utf8_lossy(&left)
            .lines()
            .any(|l| l.starts_with("me\t"))
    );
    assert_eq!(run(&["serve"]).status.code(), Some(1));
    assert_eq!(run(&["bogus"]).status.code(), Some(2));
}
