use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum Language {
    #[default]
    En,
    Uk,
}

impl Language {
    /// Fallback first.
    pub const ALL: [Self; 2] = [Self::En, Self::Uk];
}
