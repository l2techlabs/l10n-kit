//! L10nKit core: model, change log, merge rules, SQLite index and undo. No Tauri, no network.

pub mod changefile;
pub mod ids;
pub mod index;
pub mod locale;
pub mod project;
pub mod query;
pub mod record;
pub mod value;

pub use locale::{canonical_locale, is_canonical_locale, plural_categories};
pub use project::{Edit, Project};
pub use record::{CellBody, GlossaryBody, KeyBody, LocaleBody, NsBody, SettingBody, Status};
pub use value::{
    Placeholder, PlaceholderType, Platform, RawValue, Value, canonical_json, placeholders, src_hash,
};
