//! Apple Notes' note body protobuf (community schema), hand-written.

#[derive(Clone, PartialEq, prost::Message)]
pub struct NoteStoreProto {
    #[prost(message, optional, tag = "2")]
    pub document: Option<Document>,
}

#[derive(Clone, PartialEq, prost::Message)]
pub struct Document {
    #[prost(int32, optional, tag = "2")]
    pub version: Option<i32>,
    #[prost(message, optional, tag = "3")]
    pub note: Option<Note>,
}

#[derive(Clone, PartialEq, prost::Message)]
pub struct Note {
    #[prost(string, optional, tag = "2")]
    pub note_text: Option<String>,
}
