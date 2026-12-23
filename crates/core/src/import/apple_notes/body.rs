//! Note body → Markdown. Stub: the plain text, first line as the title.
use std::collections::HashMap;
use std::io::Read;

use flate2::read::GzDecoder;
use prost::Message;

use super::proto::NoteStoreProto;
use crate::import::ImportAttachment;
use crate::{Error, Result};

/// `(title, body, tags, attachments)` from a gzipped `NoteStoreProto`.
pub fn to_markdown(
    gz: &[u8],
    _titles: &HashMap<String, String>,
) -> Result<(String, String, Vec<String>, Vec<ImportAttachment>)> {
    let mut raw = Vec::new();
    GzDecoder::new(gz).read_to_end(&mut raw)?;
    let proto =
        NoteStoreProto::decode(raw.as_slice()).map_err(|e| Error::Invalid(e.to_string()))?;
    let text = proto
        .document
        .and_then(|d| d.note)
        .and_then(|n| n.note_text)
        .ok_or_else(|| Error::Invalid("no note text".into()))?;
    let (title, body) = text.split_once('\n').unwrap_or((&text, ""));
    Ok((title.trim().into(), body.into(), Vec::new(), Vec::new()))
}
