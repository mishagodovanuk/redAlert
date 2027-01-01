use crate::http::{Names, Way, Web, body, failed as web_failed};
use hickory_resolver::{
    TokioResolver,
    config::{NameServerConfig, ResolverConfig},
    net::{NetError, runtime::TokioRuntimeProvider},
    proto::{
        op::{Message, Query, ResponseCode},
        rr::{Name, RData, Record, RecordType},
    },
};
use osint_engine::{Dns, DnsAnswer, Pending, SourceError};
use osint_model::Problem;
use reqwest::header::{ACCEPT, CONTENT_TYPE};
use std::net::IpAddr;
use url::Url;

/// RFC 8484
const MESSAGE: &str = "application/dns-message";
/// Maximum DNS message size.
const LARGEST: usize = 65_535;

fn resolver(servers: &[IpAddr]) -> Result<TokioResolver, NetError> {
    // Created per query, as the system resolvers change with the network.
    let mut builder = if servers.is_empty() {
        TokioResolver::builder_tokio()?
    } else {
        let servers = servers
            .iter()
            .map(|s| NameServerConfig::udp_and_tcp(*s))
            .collect();
        let config = ResolverConfig::from_name_servers(servers);
        TokioResolver::builder_with_config(config, TokioRuntimeProvider::default())
    };
    let options = builder.options_mut();
    options.cache_size = 0; // cached by the engine
    options.attempts = 1; // retried by the engine, within the limits of the source
    builder.build()
}

fn failed(e: &NetError) -> SourceError {
    match e {
        NetError::Timeout => Problem::TimedOut.into(),
        _ => Problem::Unavailable.into(),
    }
}

fn value(data: &RData) -> (Option<u16>, String) {
    match data {
        RData::MX(m) => (Some(m.preference), m.exchange.to_string()),
        // TXT records consist of chunks that belong together.
        RData::TXT(t) => {
            let whole: Vec<u8> = t.txt_data.iter().flat_map(|p| p.iter().copied()).collect();
            (None, String::from_utf8_lossy(&whole).into_owned())
        }
        other => (None, other.to_string()),
    }
}

fn answers(records: &[Record]) -> Vec<DnsAnswer> {
    let one = |a: &Record| {
        let (priority, value) = value(&a.data);
        DnsAnswer {
            kind: a.record_type().to_string(),
            name: a.name.to_string(),
            value,
            priority,
        }
    };
    records.iter().map(one).collect()
}

/// DNS over HTTPS, using the configured route.
async fn over_https(
    way: &Way,
    server: &Url,
    name: &str,
    wanted: RecordType,
) -> Result<Vec<DnsAnswer>, SourceError> {
    let name = Name::from_utf8(name).map_err(|_| Problem::NotAccepted)?;
    let mut question = Message::query();
    question.metadata.id = 0; // RFC 8484 recommends 0 for cacheability
    question.metadata.recursion_desired = true;
    question.add_query(Query::query(name, wanted));
    let question = question.to_vec().map_err(|_| Problem::NotAccepted)?;
    let request = way.any.post(server.clone());
    let request = request
        .header(ACCEPT, MESSAGE)
        .header(CONTENT_TYPE, MESSAGE)
        .body(question);
    let mut reply = request.send().await.map_err(|e| web_failed(way, &e, server))?;
    if !reply.status().is_success() {
        return Err(Problem::Unavailable.into());
    }
    let bytes = body(&mut reply, LARGEST).await.map_err(|_| Problem::BadReply)?;
    let answer = Message::from_vec(&bytes).map_err(|_| Problem::BadReply)?;
    match answer.metadata.response_code {
        ResponseCode::NoError | ResponseCode::NXDomain => Ok(answers(&answer.answers)),
        _ => Err(Problem::Unavailable.into()),
    }
}

impl Dns for Web {
    fn query<'a>(
        &'a self,
        servers: &'a [IpAddr],
        name: &'a str,
        kind: &'a str,
    ) -> Pending<'a, Result<Vec<DnsAnswer>, SourceError>> {
        Box::pin(async move {
            let wanted: RecordType = kind.parse().map_err(|_| Problem::NotAccepted)?;
            let full = format!("{}.", name.trim_end_matches('.'));
            let way = self.way()?;
            match &way.names {
                Names::Direct => {}
                Names::OverHttps(server) => return over_https(&way, server, &full, wanted).await,
                Names::Nobody => return Err(Problem::NotCovered.into()),
            }
            let resolver = resolver(servers).map_err(|e| failed(&e))?;
            // Trailing dot, to skip the search domains.
            match resolver.lookup(full, wanted).await {
                Ok(l) => Ok(answers(l.answers())),
                Err(e) if e.is_no_records_found() => Ok(Vec::new()),
                Err(e) => Err(failed(&e)),
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hickory_resolver::proto::{op::MessageType, rr::rdata::MX};
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };

    /// Answers a query with an MX record, or with the given bytes.
    async fn ask(instead: Option<&'static [u8]>) -> Result<Vec<DnsAnswer>, SourceError> {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            let (mut s, _) = listener.accept().await.unwrap();
            let mut all = Vec::new();
            let question = loop {
                let mut part = [0; 4096];
                let n = s.read(&mut part).await.unwrap();
                all.extend_from_slice(&part[..n]);
                let end = all.windows(4).position(|w| w == b"\r\n\r\n");
                if let Some(q) = end.and_then(|e| Message::from_vec(&all[e + 4..]).ok()) {
                    break q;
                }
            };
            let mut answer = question.clone();
            answer.metadata.message_type = MessageType::Response;
            let name = question.queries[0].name().clone();
            let mail = RData::MX(MX::new(10, Name::from_ascii("mail.example.com.").unwrap()));
            answer.add_answer(Record::from_rdata(name, 60, mail));
            let body = instead.map_or_else(|| answer.to_vec().unwrap(), <[u8]>::to_vec);
            let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", body.len());
            s.write_all(&[head.as_bytes(), &body].concat()).await.unwrap();
        });
        let web = Web::new().unwrap();
        let server = format!("http://127.0.0.1:{port}/dns-query").parse().unwrap();
        over_https(&web.way().unwrap(), &server, "приклад.укр.", RecordType::MX).await
    }

    #[tokio::test]
    async fn dns_over_https_answers_like_a_name_server() {
        let found = ask(None).await.unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].kind.as_str(), found[0].priority), ("MX", Some(10)));
        assert_eq!(found[0].value, "mail.example.com.");
        let broken = ask(Some(b"<html>")).await.unwrap_err();
        assert_eq!(broken.problem, Problem::BadReply);
    }
}
