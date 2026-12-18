mod error;
mod index;
mod model;
mod note;
mod query;
mod store;
mod workspace;

pub use error::{Error, Result};
pub use index::Index;
pub use model::*;
pub use note::NoteDoc;
pub use query::{Query, parse_query};
pub use store::Store;
pub use workspace::WorkspaceDoc;
