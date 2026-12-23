//! A synthetic `NoteStore.sqlite` (community schema, no personal data) in a temp container.
use std::io::Write;
use std::path::{Path, PathBuf};

use flate2::Compression;
use flate2::write::GzEncoder;
use prost::Message;
use rusqlite::Connection;
use rusqlite::config::DbConfig;
use waymark_core::import::apple_notes::proto;

const ACCOUNT: i64 = 14;
const FOLDER: i64 = 15;
const NOTE: i64 = 12;
const ATTACHMENT: i64 = 5;
const MEDIA: i64 = 11;
/// Where the fixture's attachment files go (the iCloud account's folder).
pub const ACCOUNT_DIR: &str = "Accounts/ACCOUNT-iCloud";

/// Gzipped `NoteStoreProto` holding `text`.
pub fn body(text: &str) -> Vec<u8> {
    rich(&[(text, proto::AttributeRun::default())])
}

/// The pieces' text in order, each with its run (length filled in).
pub fn note_text(parts: &[(&str, proto::AttributeRun)]) -> proto::Note {
    proto::Note {
        note_text: Some(parts.iter().map(|p| p.0).collect()),
        attribute_run: parts
            .iter()
            .map(|(text, run)| proto::AttributeRun {
                length: Some(text.encode_utf16().count() as i32),
                ..run.clone()
            })
            .collect(),
    }
}

/// Gzipped `NoteStoreProto` made of `parts` (see [`note_text`]).
pub fn rich(parts: &[(&str, proto::AttributeRun)]) -> Vec<u8> {
    gz(&proto::NoteStoreProto {
        document: Some(proto::Document {
            version: Some(0),
            note: Some(note_text(parts)),
        }),
    })
}

pub fn gz(msg: &impl Message) -> Vec<u8> {
    let mut gz = GzEncoder::new(Vec::new(), Compression::default());
    gz.write_all(&msg.encode_to_vec()).unwrap();
    gz.finish().unwrap()
}

/// A table's mergeable data (community schema): `rows[i][j]` is a cell. The row and column
/// UUIDs in the orderings are mapped to other UUIDs that the cells use, and the columns are
/// stored in reverse, as a CRDT may.
pub fn table_data(rows: &[&[proto::Note]]) -> proto::MergableDataProto {
    use proto::*;
    let (nr, nc) = (rows.len(), rows.first().map_or(0, |r| r.len()));
    // UUID items: row ids, the rows' cell ids, column ids, the columns' cell ids.
    let uuids: Vec<Vec<u8>> = (0..2 * (nr + nc)).map(|k| vec![k as u8; 16]).collect();
    let obj = |i: usize| {
        Some(ObjectId {
            object_index: Some(i as i32),
            ..Default::default()
        })
    };
    // Entry 4 + k holds UUID item k.
    let uuid_obj = |k: usize| obj(4 + k);
    let set = |n: usize, first: usize| MergeableDataObjectEntry {
        ordered_set: Some(OrderedSet {
            ordering: Some(OrderedSetOrdering {
                array: Some(OrderedSetOrderingArray {
                    contents: None,
                    attachment: (0..n)
                        .map(|i| OrderedSetOrderingArrayAttachment {
                            index: Some(i as i32),
                            uuid: Some(uuids[first + i].clone()),
                        })
                        .collect(),
                }),
                contents: Some(Dictionary {
                    element: (0..n)
                        .map(|i| DictionaryElement {
                            key: uuid_obj(first + i),
                            value: uuid_obj(first + n + i),
                        })
                        .collect(),
                }),
            }),
            elements: None,
        }),
        ..Default::default()
    };
    let map = |key: i32, value: Option<ObjectId>| MapEntry {
        key: Some(key),
        value,
    };
    let mut entry = vec![
        MergeableDataObjectEntry {
            custom_map: Some(CustomMap {
                kind: Some(0),
                map_entry: vec![map(0, obj(1)), map(1, obj(2)), map(2, obj(3))],
            }),
            ..Default::default()
        },
        set(nr, 0),
        set(nc, 2 * nr),
        MergeableDataObjectEntry::default(),
    ];
    entry.extend((0..uuids.len()).map(|k| MergeableDataObjectEntry {
        custom_map: Some(CustomMap {
            kind: Some(1),
            map_entry: vec![map(
                3,
                Some(ObjectId {
                    unsigned_integer_value: Some(k as u64),
                    ..Default::default()
                }),
            )],
        }),
        ..Default::default()
    }));
    let mut columns = Vec::new();
    for j in 0..nc {
        let mut cells = Vec::new();
        for (i, row) in rows.iter().enumerate() {
            entry.push(MergeableDataObjectEntry {
                note: Some(row[j].clone()),
                ..Default::default()
            });
            cells.push(DictionaryElement {
                key: uuid_obj(nr + i),
                value: obj(entry.len() - 1),
            });
        }
        entry.push(MergeableDataObjectEntry {
            dictionary: Some(Dictionary { element: cells }),
            ..Default::default()
        });
        columns.push(DictionaryElement {
            key: uuid_obj(2 * nr + nc + j),
            value: obj(entry.len() - 1),
        });
    }
    columns.reverse();
    entry[3].dictionary = Some(Dictionary { element: columns });
    MergableDataProto {
        mergable_data_object: Some(MergableDataObject {
            version: Some(0),
            data: Some(MergeableDataObjectData {
                entry,
                key_item: ["crRows", "crColumns", "cellColumns", "UUIDIndex"]
                    .map(String::from)
                    .to_vec(),
                type_item: ["com.apple.notes.ICTable", "com.apple.CRDT.NSUUID"]
                    .map(String::from)
                    .to_vec(),
                uuid_item: uuids,
            }),
        }),
    }
}

/// A note row. `data` is the raw `ZICNOTEDATA.ZDATA` (use [`body`]).
pub struct Note {
    pub identifier: String,
    pub title: String,
    pub data: Vec<u8>,
    pub pinned: bool,
    pub locked: bool,
    /// Core Data seconds.
    pub created: f64,
    pub modified: f64,
}

impl Note {
    /// A note whose text is `title` then `text` on the next line.
    pub fn new(identifier: &str, title: &str, text: &str) -> Self {
        Note {
            identifier: identifier.into(),
            title: title.into(),
            data: body(&format!("{title}\n{text}")),
            pinned: false,
            locked: false,
            created: 0.0,
            modified: 0.0,
        }
    }
}

/// Writes `<container>/NoteStore.sqlite` in WAL mode. The connection stays open (like Notes
/// running) until dropped, and closing doesn't checkpoint, so the WAL is left behind.
pub struct Builder {
    pub conn: Connection,
    pub container: PathBuf,
}

impl Builder {
    pub fn new(container: &Path) -> Self {
        std::fs::create_dir_all(container).unwrap();
        let conn = Connection::open(container.join("NoteStore.sqlite")).unwrap();
        conn.set_db_config(DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, true)
            .unwrap();
        conn.pragma_update(None, "journal_mode", "WAL").unwrap();
        conn.pragma_update(None, "wal_autocheckpoint", 0).unwrap();
        conn.execute_batch(&format!(
            "CREATE TABLE Z_PRIMARYKEY (Z_ENT INTEGER PRIMARY KEY, Z_NAME VARCHAR, Z_SUPER INTEGER, Z_MAX INTEGER);
             INSERT INTO Z_PRIMARYKEY VALUES ({ACCOUNT}, 'ICAccount', 0, 0), ({FOLDER}, 'ICFolder', 0, 0), ({NOTE}, 'ICNote', 0, 0),
                ({ATTACHMENT}, 'ICAttachment', 0, 0), ({MEDIA}, 'ICMedia', 0, 0);
             CREATE TABLE ZICCLOUDSYNCINGOBJECT (
                Z_PK INTEGER PRIMARY KEY, Z_ENT INTEGER, Z_OPT INTEGER, ZIDENTIFIER VARCHAR,
                ZACCOUNTTYPE INTEGER, ZNAME VARCHAR,
                ZTITLE1 VARCHAR, ZTITLE2 VARCHAR, ZPARENT INTEGER, ZOWNER INTEGER, ZFOLDERTYPE INTEGER,
                ZFOLDER INTEGER, ZNOTEDATA INTEGER, ZISPINNED INTEGER, ZISPASSWORDPROTECTED INTEGER,
                ZMARKEDFORDELETION INTEGER, ZCREATIONDATE1 TIMESTAMP, ZCREATIONDATE3 TIMESTAMP,
                ZMODIFICATIONDATE1 TIMESTAMP,
                ZTYPEUTI VARCHAR, ZMEDIA INTEGER, ZTITLE VARCHAR, ZURLSTRING VARCHAR, ZALTTEXT VARCHAR,
                ZMERGEABLEDATA1 BLOB, ZFILENAME VARCHAR, ZPARENTATTACHMENT INTEGER);
             CREATE TABLE ZICNOTEDATA (Z_PK INTEGER PRIMARY KEY, Z_ENT INTEGER, Z_OPT INTEGER, ZNOTE INTEGER, ZDATA BLOB);"
        ))
        .unwrap();
        Builder {
            conn,
            container: container.into(),
        }
    }

    /// `kind` 1 = iCloud, 3 = On My Mac (`ZACCOUNTTYPE`). Returns its `Z_PK`.
    pub fn account(&self, name: &str, kind: i64) -> i64 {
        self.conn
            .execute(
                "INSERT INTO ZICCLOUDSYNCINGOBJECT (Z_ENT, ZIDENTIFIER, ZACCOUNTTYPE, ZNAME) VALUES (?1, ?2, ?3, ?4)",
                rusqlite::params![ACCOUNT, format!("ACCOUNT-{name}"), kind, name],
            )
            .unwrap();
        self.conn.last_insert_rowid()
    }

    /// `kind` (`ZFOLDERTYPE`): 0 plain, 1 Recently Deleted, 3 smart.
    pub fn folder(&self, account: i64, parent: Option<i64>, title: &str, kind: i64) -> i64 {
        self.conn
            .execute(
                "INSERT INTO ZICCLOUDSYNCINGOBJECT (Z_ENT, ZIDENTIFIER, ZTITLE2, ZPARENT, ZOWNER, ZFOLDERTYPE)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                rusqlite::params![FOLDER, format!("FOLDER-{title}"), title, parent, account, kind],
            )
            .unwrap();
        self.conn.last_insert_rowid()
    }

    pub fn note(&self, folder: i64, n: Note) -> i64 {
        self.conn
            .execute(
                "INSERT INTO ZICNOTEDATA (Z_ENT, ZDATA) VALUES (0, ?1)",
                [&n.data],
            )
            .unwrap();
        let data = self.conn.last_insert_rowid();
        self.conn
            .execute(
                "INSERT INTO ZICCLOUDSYNCINGOBJECT (Z_ENT, ZIDENTIFIER, ZTITLE1, ZFOLDER, ZNOTEDATA, ZISPINNED,
                 ZISPASSWORDPROTECTED, ZMARKEDFORDELETION, ZCREATIONDATE3, ZMODIFICATIONDATE1)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 0, ?8, ?9)",
                rusqlite::params![
                    NOTE,
                    n.identifier,
                    n.title,
                    folder,
                    data,
                    n.pinned,
                    n.locked,
                    n.created,
                    n.modified
                ],
            )
            .unwrap();
        let pk = self.conn.last_insert_rowid();
        self.conn
            .execute(
                "UPDATE ZICNOTEDATA SET ZNOTE = ?1 WHERE Z_PK = ?2",
                [pk, data],
            )
            .unwrap();
        pk
    }

    /// An attachment row (`ICAttachment`); returns its `Z_PK`.
    pub fn attachment(&self, id: &str, uti: &str) -> i64 {
        self.conn
            .execute(
                "INSERT INTO ZICCLOUDSYNCINGOBJECT (Z_ENT, ZIDENTIFIER, ZTYPEUTI) VALUES (?1, ?2, ?3)",
                rusqlite::params![ATTACHMENT, id, uti],
            )
            .unwrap();
        self.conn.last_insert_rowid()
    }

    /// Sets `column` of row `pk`.
    pub fn set(&self, pk: i64, column: &str, value: impl rusqlite::ToSql) {
        self.conn
            .execute(
                &format!("UPDATE ZICCLOUDSYNCINGOBJECT SET {column} = ?1 WHERE Z_PK = ?2"),
                rusqlite::params![value, pk],
            )
            .unwrap();
    }

    /// A media row named `file` for attachment `pk`, with the file (when `bytes`) under
    /// `Media/<media id>/<generation>/` of the account folder. Returns the file's path.
    pub fn media(&self, pk: i64, file: &str, bytes: Option<&[u8]>) -> PathBuf {
        let id = format!("MEDIA-{pk}");
        self.conn
            .execute(
                "INSERT INTO ZICCLOUDSYNCINGOBJECT (Z_ENT, ZIDENTIFIER, ZFILENAME) VALUES (?1, ?2, ?3)",
                rusqlite::params![MEDIA, id, file],
            )
            .unwrap();
        self.set(pk, "ZMEDIA", self.conn.last_insert_rowid());
        self.file(&format!("Media/{id}/1_0/{file}"), bytes)
    }

    /// `<account folder>/<rel>`, written when `bytes`.
    pub fn file(&self, rel: &str, bytes: Option<&[u8]>) -> PathBuf {
        let path = self.container.join(ACCOUNT_DIR).join(rel);
        if let Some(b) = bytes {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, b).unwrap();
        }
        path
    }

    /// Moves everything so far into the main file; later writes stay in the WAL.
    pub fn checkpoint(&self) {
        self.conn
            .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))
            .unwrap();
    }
}
