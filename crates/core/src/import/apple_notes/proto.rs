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

/// Mergeable data (CRDT) of a table attachment (`ZMERGEABLEDATA1`), community schema.
#[derive(Clone, PartialEq, prost::Message)]
pub struct MergableDataProto {
    #[prost(message, optional, tag = "2")]
    pub mergable_data_object: Option<MergableDataObject>,
}

#[derive(Clone, PartialEq, prost::Message)]
pub struct MergableDataObject {
    #[prost(int32, optional, tag = "2")]
    pub version: Option<i32>,
    #[prost(message, optional, tag = "3")]
    pub data: Option<MergeableDataObjectData>,
}

/// Objects refer to each other by index into `entry`; keys, types and UUIDs by index too.
#[derive(Clone, PartialEq, prost::Message)]
pub struct MergeableDataObjectData {
    #[prost(message, repeated, tag = "3")]
    pub entry: Vec<MergeableDataObjectEntry>,
    #[prost(string, repeated, tag = "4")]
    pub key_item: Vec<String>,
    #[prost(string, repeated, tag = "5")]
    pub type_item: Vec<String>,
    #[prost(bytes = "vec", repeated, tag = "6")]
    pub uuid_item: Vec<Vec<u8>>,
}

#[derive(Clone, PartialEq, prost::Message)]
pub struct MergeableDataObjectEntry {
    #[prost(message, optional, tag = "6")]
    pub dictionary: Option<Dictionary>,
    /// A cell's text.
    #[prost(message, optional, tag = "10")]
    pub note: Option<Note>,
    #[prost(message, optional, tag = "13")]
    pub custom_map: Option<CustomMap>,
    #[prost(message, optional, tag = "16")]
    pub ordered_set: Option<OrderedSet>,
}

#[derive(Clone, PartialEq, prost::Message)]
pub struct CustomMap {
    /// Index into `type_item`.
    #[prost(int32, optional, tag = "1")]
    pub kind: Option<i32>,
    #[prost(message, repeated, tag = "3")]
    pub map_entry: Vec<MapEntry>,
}

#[derive(Clone, PartialEq, prost::Message)]
pub struct MapEntry {
    /// Index into `key_item`.
    #[prost(int32, optional, tag = "1")]
    pub key: Option<i32>,
    #[prost(message, optional, tag = "2")]
    pub value: Option<ObjectId>,
}

#[derive(Clone, PartialEq, prost::Message)]
pub struct ObjectId {
    #[prost(uint64, optional, tag = "2")]
    pub unsigned_integer_value: Option<u64>,
    #[prost(string, optional, tag = "4")]
    pub string_value: Option<String>,
    #[prost(int32, optional, tag = "6")]
    pub object_index: Option<i32>,
}

#[derive(Clone, PartialEq, prost::Message)]
pub struct Dictionary {
    #[prost(message, repeated, tag = "1")]
    pub element: Vec<DictionaryElement>,
}

#[derive(Clone, PartialEq, prost::Message)]
pub struct DictionaryElement {
    #[prost(message, optional, tag = "1")]
    pub key: Option<ObjectId>,
    #[prost(message, optional, tag = "2")]
    pub value: Option<ObjectId>,
}

#[derive(Clone, PartialEq, prost::Message)]
pub struct OrderedSet {
    #[prost(message, optional, tag = "1")]
    pub ordering: Option<OrderedSetOrdering>,
    #[prost(message, optional, tag = "2")]
    pub elements: Option<Dictionary>,
}

#[derive(Clone, PartialEq, prost::Message)]
pub struct OrderedSetOrdering {
    #[prost(message, optional, tag = "1")]
    pub array: Option<OrderedSetOrderingArray>,
    /// Maps the UUIDs in `array` to the ones cells use.
    #[prost(message, optional, tag = "2")]
    pub contents: Option<Dictionary>,
}

#[derive(Clone, PartialEq, prost::Message)]
pub struct OrderedSetOrderingArray {
    #[prost(message, optional, tag = "1")]
    pub contents: Option<Note>,
    #[prost(message, repeated, tag = "2")]
    pub attachment: Vec<OrderedSetOrderingArrayAttachment>,
}

#[derive(Clone, PartialEq, prost::Message)]
pub struct OrderedSetOrderingArrayAttachment {
    #[prost(int32, optional, tag = "1")]
    pub index: Option<i32>,
    #[prost(bytes = "vec", optional, tag = "2")]
    pub uuid: Option<Vec<u8>>,
}
