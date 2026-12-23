//! A table attachment's mergeable data (gzipped CRDT protobuf, community schema) → GFM.
use std::collections::HashMap;
use std::io::Read;

use flate2::read::GzDecoder;
use prost::Message;

use super::attachments::Resolved;
use super::body::{self, Resolve};
use super::proto::{
    MergableDataProto, MergeableDataObjectData, MergeableDataObjectEntry, ObjectId,
};

/// The table as GFM, its first row the header; `resolve` is for attachments in cells. When
/// it can't be rebuilt: the cells' text as lines, and an issue.
pub fn to_gfm(gz: &[u8], resolve: Resolve) -> Resolved {
    let mut raw = Vec::new();
    let data = GzDecoder::new(gz)
        .read_to_end(&mut raw)
        .ok()
        .and_then(|_| MergableDataProto::decode(raw.as_slice()).ok())
        .and_then(|p| p.mergable_data_object?.data);
    let (mut tags, mut issues) = (Vec::new(), Vec::new());
    if let Some(rows) = data
        .as_ref()
        .and_then(|d| grid(d, resolve, &mut tags, &mut issues))
    {
        return Resolved::Block {
            md: gfm(&rows),
            issues,
            tags,
        };
    }
    // Again from scratch: a grid that failed midway may have reported some cells.
    let (mut tags, mut issues) = (Vec::new(), Vec::new());
    let lines: Vec<String> = data
        .iter()
        .flat_map(|d| &d.entry)
        .filter_map(|e| e.note.as_ref())
        .flat_map(|n| body::cell_lines(n, resolve, &mut tags, &mut issues))
        .collect();
    issues.insert(0, "Table couldn't be converted".into());
    Resolved::Block {
        md: lines.join("\n"),
        issues,
        tags,
    }
}

fn gfm(rows: &[Vec<String>]) -> String {
    let line = |cells: &[String]| format!("| {} |", cells.join(" | "));
    let mut out = vec![line(&rows[0]), line(&vec!["---".into(); rows[0].len()])];
    out.extend(rows[1..].iter().map(|r| line(r)));
    out.join("\n")
}

/// Cells by row then column; None when the structure isn't what we know.
fn grid(
    d: &MergeableDataObjectData,
    resolve: Resolve,
    tags: &mut Vec<String>,
    issues: &mut Vec<String>,
) -> Option<Vec<Vec<String>>> {
    let obj = |id: &Option<ObjectId>| {
        d.entry
            .get(usize::try_from(id.as_ref()?.object_index?).ok()?)
    };
    let uuid = |id: &Option<ObjectId>| -> Option<&[u8]> {
        let map = obj(id)?.custom_map.as_ref()?;
        let index = map
            .map_entry
            .first()?
            .value
            .as_ref()?
            .unsigned_integer_value?;
        d.uuid_item
            .get(usize::try_from(index).ok()?)
            .map(Vec::as_slice)
    };
    let root = d.entry.iter().find_map(|e| {
        let map = e.custom_map.as_ref()?;
        let kind = d.type_item.get(usize::try_from(map.kind?).ok()?)?;
        (kind == "com.apple.notes.ICTable").then_some(map)
    })?;
    let field = |name: &str| {
        root.map_entry.iter().find_map(|m| {
            let key = d.key_item.get(usize::try_from(m.key?).ok()?)?;
            if key == name { obj(&m.value) } else { None }
        })
    };
    let (rows, nr) = order(field("crRows")?, &uuid)?;
    let (cols, nc) = order(field("crColumns")?, &uuid)?;
    if nr == 0 || nc == 0 {
        return None;
    }
    let mut grid = vec![vec![String::new(); nc]; nr];
    for column in &field("cellColumns")?.dictionary.as_ref()?.element {
        // A row or column not in the ordering was deleted; its cells stay in the CRDT.
        let Some(&c) = cols.get(uuid(&column.key)?) else {
            continue;
        };
        for cell in &obj(&column.value)?.dictionary.as_ref()?.element {
            let Some(&r) = rows.get(uuid(&cell.key)?) else {
                continue;
            };
            let note = obj(&cell.value)?.note.as_ref()?;
            grid[r][c] = body::cell_lines(note, resolve, tags, issues)
                .join("<br>")
                .replace('|', "\\|");
        }
    }
    Some(grid)
}

type Uuid<'d> = dyn Fn(&Option<ObjectId>) -> Option<&'d [u8]> + 'd;

/// Position of each row (column) by the UUID its cells use, and how many there are.
fn order<'d>(
    e: &'d MergeableDataObjectEntry,
    uuid: &Uuid<'d>,
) -> Option<(HashMap<&'d [u8], usize>, usize)> {
    let ordering = e.ordered_set.as_ref()?.ordering.as_ref()?;
    let array = &ordering.array.as_ref()?.attachment;
    let mut at: HashMap<&[u8], usize> = array
        .iter()
        .enumerate()
        .filter_map(|(i, a)| Some((a.uuid.as_deref()?, i)))
        .collect();
    for el in &ordering.contents.as_ref()?.element {
        let i = *at.get(uuid(&el.key)?)?;
        at.insert(uuid(&el.value)?, i);
    }
    Some((at, array.len()))
}
