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
    #[prost(message, repeated, tag = "5")]
    pub attribute_run: Vec<AttributeRun>,
}

/// Formatting of the next `length` UTF-16 units of `note_text`.
#[derive(Clone, PartialEq, prost::Message)]
pub struct AttributeRun {
    #[prost(int32, optional, tag = "1")]
    pub length: Option<i32>,
    #[prost(message, optional, tag = "2")]
    pub paragraph_style: Option<ParagraphStyle>,
    /// 1 bold, 2 italic, 3 bold-italic.
    #[prost(int32, optional, tag = "5")]
    pub font_weight: Option<i32>,
    #[prost(int32, optional, tag = "7")]
    pub strikethrough: Option<i32>,
    #[prost(string, optional, tag = "9")]
    pub link: Option<String>,
    #[prost(message, optional, tag = "12")]
    pub attachment_info: Option<AttachmentInfo>,
}

#[derive(Clone, PartialEq, prost::Message)]
pub struct ParagraphStyle {
    /// None body, 0 title, 1 heading, 2 subheading, 4 monospaced,
    /// 100 dotted, 101 dashed, 102 numbered, 103 checklist.
    #[prost(int32, optional, tag = "1")]
    pub style_type: Option<i32>,
    #[prost(int32, optional, tag = "4")]
    pub indent_amount: Option<i32>,
    #[prost(message, optional, tag = "5")]
    pub checklist: Option<Checklist>,
    #[prost(int32, optional, tag = "8")]
    pub block_quote: Option<i32>,
}

#[derive(Clone, PartialEq, prost::Message)]
pub struct Checklist {
    #[prost(bytes = "vec", optional, tag = "1")]
    pub uuid: Option<Vec<u8>>,
    #[prost(int32, optional, tag = "2")]
    pub done: Option<i32>,
}

#[derive(Clone, PartialEq, prost::Message)]
pub struct AttachmentInfo {
    #[prost(string, optional, tag = "1")]
    pub attachment_identifier: Option<String>,
    #[prost(string, optional, tag = "2")]
    pub type_uti: Option<String>,
}
