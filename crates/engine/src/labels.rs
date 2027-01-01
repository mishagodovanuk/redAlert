use osint_model::EntityId;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum LabelBy {
    Tag,
    Source,
}

/// A tag or source with its entities.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Label {
    /// Tag or source id. `None` for entries of the user.
    pub id: Option<String>,
    pub name: Option<String>,
    pub members: Vec<EntityId>,
}
