//! Rows from a copy of `NoteStore.sqlite`. Column names differ across macOS versions.
use std::collections::{HashMap, HashSet};
use std::path::Path;

use rusqlite::{Connection, OpenFlags};

use crate::Result;

pub struct Account {
    pub pk: i64,
    pub id: String,
    pub name: String,
}

pub struct Folder {
    pub title: String,
    pub parent: Option<i64>,
    pub owner: Option<i64>,
    pub kind: i64,
}

pub struct NoteRow {
    pub identifier: String,
    pub title: Option<String>,
    pub folder: Option<i64>,
    pub pinned: bool,
    pub locked: bool,
    pub deleted: bool,
    /// Core Data seconds (since 2001-01-01).
    pub created: Option<f64>,
    pub modified: Option<f64>,
    pub data: Option<Vec<u8>>,
}

pub struct Store {
    pub accounts: Vec<Account>,
    pub folders: HashMap<i64, Folder>,
    pub notes: Vec<NoteRow>,
}

pub fn open(path: &Path) -> Result<Connection> {
    Ok(Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY,
    )?)
}

/// The columns of `ZICCLOUDSYNCINGOBJECT`.
pub fn columns(conn: &Connection) -> Result<HashSet<String>> {
    Ok(conn
        .prepare("SELECT name FROM pragma_table_info('ZICCLOUDSYNCINGOBJECT')")?
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?)
}

/// The first present of the known names (on table `alias`), else NULL.
pub fn col(cols: &HashSet<String>, alias: &str, names: &[&str]) -> String {
    let have: Vec<String> = names
        .iter()
        .filter(|n| cols.contains(**n))
        .map(|n| format!("{alias}.{n}"))
        .collect();
    match have.len() {
        0 => "NULL".into(),
        1 => have[0].clone(),
        _ => format!("COALESCE({})", have.join(", ")),
    }
}

/// None when the store doesn't have the entities we know.
pub fn read(conn: &Connection) -> Result<Option<Store>> {
    let mut ents = HashMap::new();
    for row in conn
        .prepare("SELECT Z_NAME, Z_ENT FROM Z_PRIMARYKEY")?
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?
    {
        let (name, ent) = row?;
        ents.insert(name, ent);
    }
    let (Some(&account), Some(&folder), Some(&note)) = (
        ents.get("ICAccount"),
        ents.get("ICFolder"),
        ents.get("ICNote"),
    ) else {
        return Ok(None);
    };
    let cols = columns(conn)?;
    let col = |names: &[&str]| col(&cols, "o", names);

    let accounts = conn
        .prepare(&format!(
            "SELECT o.Z_PK, o.ZIDENTIFIER, {} FROM ZICCLOUDSYNCINGOBJECT o WHERE o.Z_ENT = ?1 ORDER BY o.Z_PK",
            col(&["ZNAME"])
        ))?
        .query_map([account], |r| {
            Ok(Account {
                pk: r.get(0)?,
                id: r.get::<_, Option<String>>(1)?.unwrap_or_default(),
                name: r.get::<_, Option<String>>(2)?.unwrap_or_default(),
            })
        })?
        .collect::<rusqlite::Result<_>>()?;

    let folders = conn
        .prepare(&format!(
            "SELECT o.Z_PK, {}, {}, {}, {} FROM ZICCLOUDSYNCINGOBJECT o WHERE o.Z_ENT = ?1",
            col(&["ZTITLE2"]),
            col(&["ZPARENT"]),
            col(&["ZOWNER"]),
            col(&["ZFOLDERTYPE"]),
        ))?
        .query_map([folder], |r| {
            Ok((
                r.get(0)?,
                Folder {
                    title: r.get::<_, Option<String>>(1)?.unwrap_or_default(),
                    parent: r.get(2)?,
                    owner: r.get(3)?,
                    kind: r.get::<_, Option<i64>>(4)?.unwrap_or(0),
                },
            ))
        })?
        .collect::<rusqlite::Result<_>>()?;

    let notes = conn
        .prepare(&format!(
            "SELECT o.ZIDENTIFIER, {}, {}, {}, {}, {}, {}, {}, d.ZDATA
             FROM ZICCLOUDSYNCINGOBJECT o LEFT JOIN ZICNOTEDATA d ON d.Z_PK = {}
             WHERE o.Z_ENT = ?1 ORDER BY o.Z_PK",
            col(&["ZTITLE1"]),
            col(&["ZFOLDER"]),
            col(&["ZISPINNED"]),
            col(&["ZISPASSWORDPROTECTED"]),
            col(&["ZMARKEDFORDELETION"]),
            col(&["ZCREATIONDATE3", "ZCREATIONDATE1"]),
            col(&["ZMODIFICATIONDATE1"]),
            col(&["ZNOTEDATA"]),
        ))?
        .query_map([note], |r| {
            let flag = |i| r.get::<_, Option<i64>>(i).map(|v| v.unwrap_or(0) != 0);
            Ok(NoteRow {
                identifier: r.get::<_, Option<String>>(0)?.unwrap_or_default(),
                title: r.get(1)?,
                folder: r.get(2)?,
                pinned: flag(3)?,
                locked: flag(4)?,
                deleted: flag(5)?,
                created: r.get(6)?,
                modified: r.get(7)?,
                data: r.get(8)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;

    Ok(Some(Store {
        accounts,
        folders,
        notes,
    }))
}
