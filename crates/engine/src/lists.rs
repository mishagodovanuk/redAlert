//! Downloaded lists.

use crate::{Engine, LibraryError, ListInfo, library::ready};
use osint_model::Problem;
use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ListState {
    pub source: String,
    /// `None` if it was never downloaded, or if its address or rules have changed.
    pub list: Option<ListInfo>,
    /// Why the last update failed. The previous list stays in use.
    pub problem: Option<Problem>,
    pub detail: Option<String>,
}

impl Engine {
    pub fn lists(&self, sources: &[String]) -> Result<Vec<ListState>, LibraryError> {
        let mut all = Vec::new();
        for id in sources {
            let entry = self.library()?.get(id)?;
            let Some(source) = ready(self.kinds()?, id, entry.row.revision, entry.record) else {
                continue;
            };
            let (list, failed) = match source.runner.list() {
                Ok(None) => continue,
                Ok(Some(list)) => (list, None),
                Err(e) => (None, Some(e)),
            };
            all.push(ListState {
                source: id.clone(),
                list,
                problem: failed.as_ref().map(|e| e.problem),
                detail: failed.and_then(|e| e.detail),
            });
        }
        Ok(all)
    }

    /// Updates a list. On failure the old one stays and the error is part of the state.
    pub async fn update_list(&self, id: &str) -> Result<ListState, LibraryError> {
        let entry = self.library()?.get(id)?;
        let source = ready(self.kinds()?, id, entry.row.revision, entry.record);
        let source = source.ok_or(LibraryError::NotAllowed)?;
        if !matches!(source.runner.list(), Ok(Some(_)) | Err(_)) {
            return Err(LibraryError::NotAllowed);
        }
        let quiet = self.case().is_ok_and(|c| c.is_protected());
        let failed = self.runs.update_list(source, quiet).await.err();
        let mut state = self
            .lists(&[id.to_owned()])?
            .pop()
            .ok_or(LibraryError::NotAllowed)?;
        if let Some(e) = failed {
            state.problem = Some(e.problem);
            state.detail = e.detail;
        }
        Ok(state)
    }

    /// Purges a trashed source and its list.
    pub fn purge_source(&self, id: &str) -> Result<(), LibraryError> {
        self.library()?.purge(id)?;
        if let Some(kinds) = &self.kinds {
            kinds.forget(id);
        }
        Ok(())
    }
}
