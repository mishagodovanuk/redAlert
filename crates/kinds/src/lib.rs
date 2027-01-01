//! One runner per source kind.
//!
//! Runners are generic: anything specific to a provider is in its record. Network access goes through the
//! ports, and limits, keys and local addresses are checked by [`osint_engine::Context`].

mod change;
mod check;
mod curl;
mod dns;
mod format;
mod http;
mod list;
mod mapping;
mod parts;
mod path;
mod phone;
mod script;
mod scrub;
mod site;
mod template;

#[cfg(fuzzing)]
#[doc(hidden)]
pub mod fuzzing;

use dns::DnsRunner;
use http::HttpRunner;
use list::{ListRunner, Lists};
use osint_engine::{Dns, Draft, Http, Kinds, ListStore, Preview, Runner, SourceError};
use osint_model::{Entity, Flaw, Problem, SourceKind, SourceRecord, SourceRequest};
use phone::PhoneRunner;
use script::ScriptRunner;
use site::SiteRunner;
use std::sync::Arc;
use template::Vars;

pub struct AllKinds {
    http: Arc<dyn Http>,
    dns: Arc<dyn Dns>,
    lists: Option<Arc<Lists>>,
}

impl std::fmt::Debug for AllKinds {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AllKinds").finish_non_exhaustive()
    }
}

impl AllKinds {
    #[must_use]
    pub fn new(http: Arc<dyn Http>, dns: Arc<dyn Dns>) -> Self {
        Self {
            http,
            dns,
            lists: None,
        }
    }

    /// Storage for downloaded lists. List sources don't run without it.
    #[must_use]
    pub fn with_lists(self, store: Arc<dyn ListStore>) -> Self {
        Self {
            lists: Some(Arc::new(Lists::new(store))),
            ..self
        }
    }
}

impl Kinds for AllKinds {
    fn check(&self, record: &SourceRecord) -> Vec<Flaw> {
        check::check(record)
    }

    fn runner(&self, record: Arc<SourceRecord>) -> Option<Arc<dyn Runner>> {
        match record.kind {
            SourceKind::Http => Some(Arc::new(HttpRunner::new(Arc::clone(&self.http), record))),
            SourceKind::Dns => Some(Arc::new(DnsRunner::new(Arc::clone(&self.dns), record))),
            SourceKind::Site => Some(Arc::new(SiteRunner::new(Arc::clone(&self.http), record))),
            SourceKind::Phone => Some(Arc::new(PhoneRunner::new(record))),
            SourceKind::Script => Some(Arc::new(ScriptRunner::new(record))),
            SourceKind::Link => None,
            SourceKind::List => {
                let lists = Arc::clone(self.lists.as_ref()?);
                Some(Arc::new(ListRunner::new(Arc::clone(&self.http), record, lists)))
            }
        }
    }

    fn forget(&self, source: &str) {
        if let Some(l) = &self.lists {
            l.forget(source);
        }
    }

    fn preview(&self, record: &SourceRecord) -> Preview {
        let mut hosts = Vec::new();
        let mut add = |url: &str| {
            let mut host = template::host(url);
            for (name, value) in &record.input.params {
                host = host.replace(&format!("{{{{param.{name}}}}}"), value);
            }
            if !host.is_empty() && !hosts.contains(&host) {
                hosts.push(host);
            }
        };
        let requests = match record.kind {
            SourceKind::List => {
                record.requests.iter().for_each(|q| add(&q.url));
                0 // downloaded now and then, not per lookup
            }
            SourceKind::Site => {
                record.requests.iter().for_each(|q| add(&q.url));
                2 // the second only after a hit
            }
            SourceKind::Http => {
                for q in &record.requests {
                    if let Some(l) = &q.server_lookup {
                        add(&l.url);
                    }
                    add(&q.url);
                }
                let lists = record.requests.iter().filter(|q| q.server_lookup.is_some());
                let pages = |q: &SourceRequest| q.pages.as_ref().map_or(1, |p| p.most as usize);
                record.requests.iter().map(pages).sum::<usize>() + lists.count()
            }
            SourceKind::Dns => {
                let rules = record.dns.as_ref();
                hosts = rules.map(|d| d.servers.clone()).unwrap_or_default();
                rules.map_or(0, |d| d.records.len())
            }
            SourceKind::Phone => 0, // local only
            // Hosts are unknown for scripts.
            SourceKind::Script => 1,
            SourceKind::Link => {
                record.link.iter().for_each(|l| add(l));
                0
            }
        };
        Preview {
            requests: u32::try_from(requests).unwrap_or(u32::MAX),
            hosts,
            credential: record.auth.as_ref().map(|a| a.credential.clone()),
        }
    }

    fn read_curl(&self, text: &str, value: &str) -> Option<Draft> {
        curl::draft(text, value)
    }

    fn link(&self, record: &SourceRecord, input: Option<&Entity>) -> Result<String, SourceError> {
        let link = record.link.as_deref().ok_or(Problem::NotAccepted)?;
        let Some(input) = input else {
            return template::address(link, &Vars::default());
        };
        if !record.input.types.contains(input.kind()) {
            return Err(Problem::NotAccepted.into());
        }
        let vars = Vars::of(&record.input, input, &std::collections::BTreeMap::new())?;
        template::address(link, &vars)
    }
}
