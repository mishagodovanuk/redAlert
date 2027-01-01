//! DNS sources.

use crate::{mapping, template::Vars};
use osint_engine::{Context, Dns, DnsAnswer, Pending, Runner, SourceError};
use osint_model::{Entity, EntityType, Problem, SourceRecord};
use serde_json::{Value, json};
use std::{net::IpAddr, sync::Arc};

pub(crate) struct DnsRunner {
    dns: Arc<dyn Dns>,
    record: Arc<SourceRecord>,
}

/// Reverse lookup name.
fn reverse(address: IpAddr) -> String {
    match address {
        IpAddr::V4(a) => {
            let [a, b, c, d] = a.octets();
            format!("{d}.{c}.{b}.{a}.in-addr.arpa")
        }
        IpAddr::V6(a) => {
            let hex = format!("{:032x}", u128::from(a));
            let digits: Vec<String> = hex.chars().rev().map(String::from).collect();
            format!("{}.ip6.arpa", digits.join("."))
        }
    }
}

/// Answers become rows, so the normal mapping applies.
fn row(a: &DnsAnswer) -> Value {
    json!({ "type": a.kind, "name": a.name, "value": a.value, "priority": a.priority })
}

impl DnsRunner {
    pub fn new(dns: Arc<dyn Dns>, record: Arc<SourceRecord>) -> Self {
        Self { dns, record }
    }

    async fn look_up(&self, input: &Entity, context: &Context) -> Result<(), SourceError> {
        let rules = self.record.dns.as_ref().ok_or(Problem::NotAccepted)?;
        let vars = Vars::of(&self.record.input, input, context.params())?;
        let address = (*input.kind() == EntityType::IP)
            .then(|| vars.value().parse::<IpAddr>().map_err(|_| Problem::NotAccepted))
            .transpose()?;
        let name = address.map_or_else(|| vars.value().to_owned(), reverse);
        let servers: Vec<IpAddr> = rules.servers.iter().filter_map(|s| s.parse().ok()).collect();
        let approved = context.local_addresses().await;
        for s in servers.iter().filter(|s| !osint_engine::is_public(**s)) {
            let host = if s.is_ipv6() {
                format!("[{s}]")
            } else {
                s.to_string()
            };
            // Approvals are stored as origins, so a resolver is represented as one.
            let ok = approved
                .iter()
                .any(|a| a.split("://").nth(1) == Some(host.as_str()));
            if !ok {
                return Err(SourceError::with(
                    Problem::LocalAddress,
                    format!("https://{host}"),
                ));
            }
        }
        let types = rules
            .records
            .iter()
            .filter(|t| (*t == "PTR") == address.is_some());
        let mut failed = None;
        let mut answered = false;
        for kind in types {
            let ask = || async {
                let mut rows: Vec<Value> = Vec::new();
                for a in self.dns.query(&servers, &name, kind).await? {
                    let r = row(&a);
                    if !rows.contains(&r) {
                        rows.push(r);
                    }
                }
                Ok(Value::Array(rows).to_string().into_bytes())
            };
            match context.fetch(kind, ask).await {
                Ok(reply) => {
                    answered = true;
                    context.show(kind, &name, None, &reply.body);
                    let rows: Value = serde_json::from_slice(&reply.body)
                        .map_err(|_| SourceError::with(Problem::BadReply, kind))?;
                    let source = context.source_id();
                    let findings = mapping::read(&self.record.mapping, kind, &rows, input, &vars, source);
                    context.show_data(kind, || crate::format::sample(&rows, &mut 1000));
                    let read = findings.ok_or_else(|| SourceError::with(Problem::BadReply, "mapping"))?;
                    context.found(read.found, Some(&reply)).await?;
                }
                // Some servers refuse certain types. Only fail if none worked.
                Err(e) if answered => failed = failed.or(Some(e)),
                Err(e) => return Err(e),
            }
        }
        failed.map_or(Ok(()), Err)
    }
}

impl Runner for DnsRunner {
    fn run<'a>(&'a self, input: &'a Entity, context: &'a Context) -> Pending<'a, Result<(), SourceError>> {
        Box::pin(self.look_up(input, context))
    }
}

#[cfg(test)]
mod tests {
    use super::reverse;

    #[test]
    fn addresses_are_reversed() {
        assert_eq!(reverse([192, 0, 2, 1].into()), "1.2.0.192.in-addr.arpa");
        let v6 = reverse("2001:db8::1".parse().unwrap_or([0; 16].into()));
        assert!(
            v6.starts_with("1.0.0.0.") && v6.ends_with("8.b.d.0.1.0.0.2.ip6.arpa"),
            "{v6}"
        );
        assert_eq!(v6.len(), 72);
    }
}
