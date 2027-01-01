//! Looks for a newer version of the app. Only on request, and nothing is downloaded or installed.

use crate::{Engine, LibraryError, updates::download};
use osint_model::Problem;
use semver::Version;
use serde::{Deserialize, Serialize};

const LARGEST_LIST: usize = 4 << 20;

/// Where releases are published.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Releases {
    /// JSON list in the format of the GitHub API.
    pub list: String,
    /// Page for the browser.
    pub page: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Release {
    pub version: String,
    /// E.g. `2027-01-31`.
    pub day: Option<String>,
}

#[derive(Deserialize)]
struct Row {
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    published_at: Option<String>,
}

/// Newest release after `now`. Test versions are only offered to users of a test version.
fn newer(now: &Version, rows: Vec<Row>) -> Option<Release> {
    rows.into_iter()
        .filter(|r| !r.draft)
        .filter_map(|r| {
            let version = Version::parse(r.tag_name.strip_prefix('v')?).ok()?;
            let test = r.prerelease || !version.pre.is_empty();
            (version > *now && (!test || !now.pre.is_empty())).then_some((version, r.published_at))
        })
        .max_by(|a, b| a.0.cmp(&b.0))
        .map(|(version, at)| Release {
            version: version.to_string(),
            day: at.as_deref().and_then(crate::date::day),
        })
}

impl Engine {
    /// Asks for a newer version of the app, `None` if this one is the newest.
    pub async fn newer_release(&self) -> Result<Option<Release>, LibraryError> {
        let at = self.library()?.releases().ok_or(LibraryError::NotAllowed)?;
        let http = self.http.as_deref().ok_or(LibraryError::Missing)?;
        let bad = |_| LibraryError::Download(Problem::BadReply.into());
        let body = download(http, &at.list, LARGEST_LIST)
            .await
            .map_err(LibraryError::Download)?;
        let rows: Vec<Row> = serde_json::from_slice(&body).map_err(bad)?;
        let now = Version::parse(self.version()).map_err(|_| LibraryError::Damaged)?;
        Ok(newer(&now, rows))
    }

    /// Page with all releases.
    pub fn release_page(&self) -> Result<String, LibraryError> {
        let at = self.library()?.releases().ok_or(LibraryError::NotAllowed)?;
        Ok(at.page.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(now: &str, tags: &[(&str, bool)]) -> Option<String> {
        let rows = tags.iter().map(|(tag, prerelease)| Row {
            tag_name: (*tag).to_owned(),
            draft: false,
            prerelease: *prerelease,
            published_at: None,
        });
        newer(&Version::parse(now).ok()?, rows.collect()).map(|r| r.version)
    }

    #[test]
    fn versions_are_compared_by_number() {
        let all = [("v0.9.0", false), ("v0.10.0", false), ("v0.2.0", false)];
        assert_eq!(found("0.9.0", &all).as_deref(), Some("0.10.0"));
        assert_eq!(found("0.10.0", &all), None);
        assert_eq!(found("1.0.0", &all), None);
        assert_eq!(
            found("0.1.0", &[("latest", false), ("0.5.0", false), ("v1", false)]),
            None
        );
    }

    #[test]
    fn test_versions_are_for_those_who_use_one() {
        let all = [
            ("v1.0.0", false),
            ("v1.1.0-beta.2", true),
            ("v1.1.0-beta.10", false),
        ];
        assert_eq!(found("0.9.0", &all).as_deref(), Some("1.0.0"));
        assert_eq!(found("1.0.0", &all), None);
        assert_eq!(found("1.0.0-alpha.1", &all).as_deref(), Some("1.1.0-beta.10"));
        assert_eq!(
            found("1.1.0-beta.10", &[("v1.1.0", false)]).as_deref(),
            Some("1.1.0")
        );
    }
}
