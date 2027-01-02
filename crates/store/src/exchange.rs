//! Import and export of a whole case. Imports are untrusted and fully validated.

use crate::{
    Result,
    act::{claim, insert_untracked, parse, reindex, word},
    case::{MAX_REPLY, period, save_reply, text, unpack, write_details, write_report},
    db,
    read::{self, TOP, confidence, confidence_number},
};
use osint_engine::{
    ApartData, CaptureData, CaseData, CaseDetails, CaseError, ClaimData, DismissalData, EntityData,
    ExportOptions, GraphData, LinkData, MOST_REPLIES, MergeData, NoteData, Position, Renumber, ReplyData,
    RunData, page_address,
};
use osint_model::{
    CaptureId, CaptureWay, Entity, EntityId, EntityType, GraphId, LinkId, Maker, Property, RunId, SHARE,
    Share, tidy,
};
use rusqlite::{Connection, Row, params};
use std::collections::{BTreeSet, HashMap, HashSet};

/// (claim, run, reply), using the ids of the file.
type Said = (ClaimData, Option<i64>, Option<i64>);
type About = (Option<i64>, Option<i64>);

/// Range of a JavaScript `Date`.
const LAST_MOMENT: i64 = 8_640_000_000_000_000;

fn collect<T>(
    c: &Connection,
    sql: &str,
    read: impl FnMut(&Row<'_>) -> rusqlite::Result<T>,
) -> Result<Vec<T>> {
    c.prepare(sql)
        .and_then(|mut s| s.query_map([], read)?.collect())
        .map_err(db)
}

// ---- Export

#[derive(Clone, Copy)]
pub(crate) enum Numbers {
    /// Renumber from 1 in the old order, so the output is deterministic.
    New,
    Own,
}

impl Numbers {
    fn of(self, ids: impl IntoIterator<Item = i64>) -> HashMap<i64, i64> {
        match self {
            Self::New => ids.into_iter().zip(1..).collect(),
            Self::Own => ids.into_iter().map(|id| (id, id)).collect(),
        }
    }
}

/// Active claims by subject. Keep the order: the user's latest entry wins.
fn claims(c: &Connection, column: &str, about: &HashMap<i64, i64>) -> Result<HashMap<i64, Vec<Said>>> {
    let sql = format!(
        "SELECT c.{column}, c.property, c.value, c.maker, c.run, c.confidence, c.valid_from, c.valid_to, c.from_within,
            c.to_within, c.fetched, c.reply, c.verdict
         FROM claims c LEFT JOIN runs r ON r.id = c.run
         WHERE c.{column} IS NOT NULL AND ifnull(r.withdrawn, 0) = 0 ORDER BY c.fetched, c.id"
    );
    let all = collect(c, &sql, |r| {
        let number: i64 = r.get(5)?;
        let period = read::period(r, 6)?;
        let claim = ClaimData {
            property: r.get(1)?,
            value: r.get(2)?,
            maker: match r.get_ref(3)?.as_str()? {
                "user" => Maker::User,
                "derived" => Maker::Derived,
                _ => Maker::Source,
            },
            run: None,
            confidence: (number > 0).then(|| confidence(number)),
            from: period.from,
            to: period.to,
            from_within: period.from_within,
            to_within: period.to_within,
            fetched_at: r.get(10)?,
            reply: None,
            verdict: r.get(12)?,
        };
        Ok((r.get::<_, i64>(0)?, (claim, r.get(4)?, r.get(11)?)))
    })?;
    let mut found: HashMap<_, Vec<_>> = HashMap::new();
    for (id, claim) in all {
        if about.contains_key(&id) {
            found.entry(id).or_default().push(claim);
        }
    }
    Ok(found)
}

/// Collects everything visible. Deleted items and withdrawn runs must not leak into the export.
pub(crate) fn dump(c: &Connection, options: ExportOptions, numbers: Numbers) -> Result<CaseData> {
    let shown: HashSet<i64> = read::entities(c, None, u32::MAX)?
        .iter()
        .map(|e| e.id.0)
        .collect();
    // Entities merged into a visible one belong to it.
    let sql = format!(
        "{TOP} SELECT e.id, e.type, e.value, e.display, e.deleted, ifnull(t.root, e.id)
         FROM entities e LEFT JOIN top t ON t.id = e.id ORDER BY e.id"
    );
    let mut entities = collect(c, &sql, |r| {
        let row: (i64, String, String, String, bool) =
            (r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?);
        Ok((row, r.get::<_, i64>(5)?))
    })?;
    entities.retain(|(_, root)| shown.contains(root));
    let entity_ids = numbers.of(entities.iter().map(|((id, ..), _)| *id));
    let there: HashSet<i64> = entities.iter().filter(|(e, _)| !e.4).map(|(e, _)| e.0).collect();

    let mut links = collect(
        c,
        "SELECT id, from_id, to_id, relation FROM links WHERE deleted = 0 ORDER BY id",
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
    )?;
    links.retain(|(_, a, b, _): &(i64, i64, i64, String)| there.contains(a) && there.contains(b));
    let mut link_claims = claims(c, "link", &Numbers::Own.of(links.iter().map(|l| l.0)))?;
    links.retain(|(id, ..)| link_claims.contains_key(id));
    let link_ids = numbers.of(links.iter().map(|l| l.0));
    let mut entity_claims = claims(c, "entity", &entity_ids)?;

    // Keep runs without results. Only their input may be missing.
    let used: HashSet<i64> = entity_claims
        .values()
        .chain(link_claims.values())
        .flatten()
        .filter_map(|(_, run, _)| *run)
        .collect();
    let mut runs = collect(
        c,
        "SELECT id, source, source_name, revision, origin, input, started, finished, outcome, problem, page, whole, asked_with
         FROM runs WHERE withdrawn = 0 ORDER BY id",
        |r| {
            let words: (Option<String>, Option<String>) = (r.get(8)?, r.get(9)?);
            let run = RunData {
                id: RunId(r.get(0)?),
                source: r.get(1)?,
                source_name: r.get(2)?,
                revision: r.get(3)?,
                origin: r.get(4)?,
                input: None,
                page: r.get(10)?,
                whole: Some(r.get(11)?),
                asked_with: read::with(r, 12)?,
                started: r.get(6)?,
                finished: r.get(7)?,
                outcome: None,
                problem: None,
            };
            Ok((run, r.get::<_, i64>(5)?, words))
        },
    )?;
    runs.retain(|(run, input, _)| entity_ids.contains_key(input) || used.contains(&run.id.0));
    let run_ids = numbers.of(runs.iter().map(|(r, ..)| r.id.0));

    let mut replies: BTreeSet<i64> = entity_claims
        .values()
        .chain(link_claims.values())
        .flatten()
        .filter_map(|(_, _, reply)| reply.filter(|_| options.replies))
        .collect();
    let mut capture_ids = HashMap::new();
    let captures: Vec<CaptureData> = if options.captures {
        captures(c)?
            .into_iter()
            .filter(|(_, c)| entity_ids.contains_key(&c.entity.0))
            .zip(1..)
            .filter_map(|((id, c), number)| {
                capture_ids.insert(id, number);
                Some(CaptureData {
                    entity: entity_ids.get(&c.entity.0).copied().map(EntityId)?,
                    run: c.run.and_then(|r| run_ids.get(&r.0).copied()).map(RunId),
                    ..c
                })
            })
            .collect()
    } else {
        Vec::new()
    };
    replies.extend(captures.iter().flat_map(|c| [c.picture, c.text]).flatten());
    let reply_ids = Numbers::New.of(replies.iter().copied());
    let finished = |claims: Option<Vec<Said>>| {
        let number = |ids: &HashMap<i64, i64>, id: Option<i64>| id.and_then(|i| ids.get(&i).copied());
        claims
            .unwrap_or_default()
            .into_iter()
            .map(|(claim, run, reply)| ClaimData {
                run: number(&run_ids, run).map(RunId),
                reply: number(&reply_ids, reply),
                ..claim
            })
            .collect::<Vec<_>>()
    };

    let mut tags: HashMap<i64, Vec<String>> = HashMap::new();
    for (of, tag) in collect(c, "SELECT entity, tag FROM tags ORDER BY tag", |r| {
        Ok((r.get(0)?, r.get(1)?))
    })? {
        tags.entry(of).or_default().push(tag);
    }
    let mut notes: HashMap<i64, Vec<NoteData>> = HashMap::new();
    if options.notes {
        let sql = "SELECT entity, text, at FROM notes ORDER BY id";
        for (of, text, at) in collect(c, sql, |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))? {
            notes.entry(of).or_default().push(NoteData { text, at });
        }
    }
    let new = |id: i64| entity_ids.get(&id).copied().map(EntityId);
    let merges = collect(
        c,
        "SELECT kept, merged, reason, at FROM merges ORDER BY id",
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
    )?;
    let mut graphs = Vec::new();
    let mut graph_ids = HashMap::new();
    for g in read::graphs(c)? {
        graph_ids.insert(g.id.0, graph_ids.len() as i64 + 1);
        let mut positions = read::positions(c, g.id)?;
        positions.retain_mut(|p| {
            new(p.entity.0).is_some_and(|id| {
                p.entity = id;
                true
            })
        });
        positions.sort_by_key(|p| p.entity);
        graphs.push(GraphData {
            name: g.name,
            positions,
        });
    }
    let report = match read::report(c)? {
        Some(report) if options.notes && matches!(numbers, Numbers::New) => {
            Some(report.renumbered(&Renumber {
                entity: &|id| new(id.0),
                link: &|id| link_ids.get(&id.0).copied().map(LinkId),
                capture: &|id| capture_ids.get(&id.0).copied().map(CaptureId),
                run: &|id| run_ids.get(&id.0).copied().map(RunId),
                graph: &|id| graph_ids.get(&id.0).copied().map(GraphId),
            }))
        }
        _ => None,
    };
    Ok(CaseData {
        report,
        details: if options.notes {
            read::details_of_case(c)?
        } else {
            CaseDetails::default()
        },
        links: links
            .into_iter()
            .filter_map(|(id, from, to, relation)| {
                Some(LinkData {
                    id: LinkId(*link_ids.get(&id)?),
                    from: new(from)?,
                    to: new(to)?,
                    relation,
                    claims: finished(link_claims.remove(&id)),
                })
            })
            .collect(),
        merges: merges
            .into_iter()
            .filter_map(|(kept, merged, reason, at)| {
                Some(MergeData {
                    kept: new(kept)?,
                    merged: new(merged)?,
                    reason,
                    at,
                })
            })
            .collect(),
        runs: runs
            .into_iter()
            .map(|(run, input, (outcome, problem))| {
                Ok(RunData {
                    id: run_ids.get(&run.id.0).copied().map_or(run.id, RunId),
                    input: new(input),
                    outcome: outcome.map(parse).transpose()?,
                    problem: problem.map(parse).transpose()?,
                    ..run
                })
            })
            .collect::<Result<_>>()?,
        replies: bodies(c, &replies)?,
        captures: captures
            .into_iter()
            .map(|c| CaptureData {
                picture: c.picture.and_then(|id| reply_ids.get(&id).copied()),
                text: c.text.and_then(|id| reply_ids.get(&id).copied()),
                ..c
            })
            .collect(),
        dismissals: if options.notes {
            read::dismissals(c)?
                .into_iter()
                .filter_map(|d| {
                    Some(DismissalData {
                        about: new(d.about.0)?,
                        rule: d.rule,
                        reason: d.reason,
                        count: d.count,
                        at: d.at,
                    })
                })
                .collect()
        } else {
            Vec::new()
        },
        apart: if options.notes {
            let pairs = read::apart(c)?.into_iter();
            pairs
                .filter_map(|a| {
                    Some(ApartData {
                        one: new(a.one.0)?,
                        other: new(a.other.0)?,
                        reason: a.reason,
                        at: a.at,
                    })
                })
                .collect()
        } else {
            Vec::new()
        },
        graphs,
        entities: entities
            .into_iter()
            .map(|((id, kind, value, display, deleted), _)| {
                Ok(EntityData {
                    id: new(id).ok_or(CaseError::Damaged)?,
                    kind: EntityType::try_from(kind).map_err(|_| CaseError::Damaged)?,
                    value,
                    display,
                    deleted,
                    claims: finished(entity_claims.remove(&id)),
                    tags: tags.remove(&id).unwrap_or_default(),
                    notes: notes.remove(&id).unwrap_or_default(),
                })
            })
            .collect::<Result<_>>()?,
    })
}

fn captures(c: &Connection) -> Result<Vec<(i64, CaptureData)>> {
    let sql = "SELECT entity, run, page, title, at, way, picture, text, hash, id FROM captures ORDER BY id";
    collect(c, sql, |r| {
        Ok((
            CaptureData {
                entity: EntityId(r.get(0)?),
                run: r.get::<_, Option<i64>>(1)?.map(RunId),
                page: r.get(2)?,
                title: r.get(3)?,
                at: r.get(4)?,
                way: CaptureWay::Hand,
                picture: r.get(6)?,
                text: r.get(7)?,
                hash: r.get(8)?,
            },
            r.get::<_, String>(5)?,
            r.get::<_, i64>(9)?,
        ))
    })?
    .into_iter()
    .map(|(row, way, id)| {
        let way = parse(way)?;
        Ok((id, CaptureData { way, ..row }))
    })
    .collect()
}

fn bodies(c: &Connection, ids: &BTreeSet<i64>) -> Result<Vec<ReplyData>> {
    let mut all = Vec::with_capacity(ids.len());
    let mut left = MOST_REPLIES;
    for (id, number) in ids.iter().zip(1..) {
        let (packed, hash): (Vec<u8>, Vec<u8>) = c
            .prepare_cached("SELECT body, hash FROM replies WHERE id = ?1")
            .and_then(|mut s| s.query_row([id], |r| Ok((r.get(0)?, r.get(1)?))))
            .map_err(db)?;
        let body = unpack(&packed, &hash)?;
        left = left.checked_sub(body.len() as u64).ok_or(CaseError::TooLarge)?;
        all.push(ReplyData::new(number, body));
    }
    Ok(all)
}

// ---- Import

fn sound(ok: bool) -> Result<()> {
    if ok { Ok(()) } else { Err(CaseError::BadExport) }
}

/// Renormalises an entity. Rejects a display text that doesn't belong to its value.
fn entity(e: &EntityData) -> Result<Entity> {
    if !e.kind.needs_identity()
        && let Ok(read) = Entity::new(e.kind.clone(), &e.display)
        && read.value() == e.value
    {
        return Ok(read);
    }
    Entity::stored(e.kind.clone(), &e.value, &e.display).map_err(|_| CaseError::BadExport)
}

fn moment(at: i64) -> Result<i64> {
    sound((-LAST_MOMENT..=LAST_MOMENT).contains(&at))?;
    Ok(at)
}

/// Fills an empty case, all or nothing.
pub(crate) fn fill(c: &mut Connection, data: &CaseData) -> Result<()> {
    let tx = c
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(db)?;
    fill_in(&tx, data).map_err(|e| match e {
        // Constraint violations are caused by the input.
        CaseError::Storage(inner)
            if inner
                .downcast_ref::<rusqlite::Error>()
                .and_then(rusqlite::Error::sqlite_error_code)
                == Some(rusqlite::ErrorCode::ConstraintViolation) =>
        {
            CaseError::BadExport
        }
        CaseError::NotAllowed | CaseError::NotFound | CaseError::Damaged => CaseError::BadExport,
        e => e,
    })?;
    tx.commit().map_err(db)
}

fn fill_in(c: &Connection, data: &CaseData) -> Result<()> {
    write_details(c, &data.details)?;
    let mut kinds = HashMap::new();
    for e in &data.entities {
        let found = entity(e)?;
        sound(e.id.0 > 0 && kinds.insert(e.id, &e.kind).is_none())?;
        c.prepare_cached(
            "INSERT INTO entities(id, type, value, display, deleted) VALUES(?1, ?2, ?3, ?4, ?5)",
        )
        .and_then(|mut s| {
            s.execute(params![
                e.id.0,
                found.kind().as_str(),
                found.value(),
                found.display(),
                e.deleted
            ])
        })
        .map_err(db)?;
    }
    let known = |id: &EntityId| sound(kinds.contains_key(id));

    let mut runs = HashSet::new();
    let mut gone = None;
    for r in &data.runs {
        sound(r.id.0 > 0 && runs.insert(r.id))?;
        sound(r.outcome.is_some() == r.finished.is_some() && (r.problem.is_none() || r.finished.is_some()))?;
        r.finished.map(moment).transpose()?;
        // Page runs are always finished.
        sound(
            r.page.is_none() || (r.finished.is_some() && r.page.as_deref().and_then(page_address) == r.page),
        )?;
        let input = if let Some(id) = &r.input {
            known(id)?;
            id.0
        } else if let Some(id) = gone {
            id
        } else {
            // Placeholder for deleted inputs. Can't clash, as no real value is empty.
            c.execute(
                "INSERT INTO entities(type, value, display, deleted) VALUES('removed', '', '', 1)",
                [],
            )
            .map_err(db)?;
            *gone.insert(c.last_insert_rowid())
        };
        let started = moment(r.started)?;
        let whole = r
            .whole
            .unwrap_or(r.page.is_none() && r.finished != Some(r.started));
        sound(!whole || r.page.is_none())?;
        let known = |s: &String| tidy(s) == *s && !s.is_empty() && s.len() <= 4096;
        sound(
            r.asked_with
                .iter()
                .all(|w| known(&w.number) && w.number.contains(':') && w.by.iter().all(known)),
        )?;
        let with = read::with_text(r.asked_with.as_ref())?;
        let origin = r.origin.as_deref().map(tidy).filter(|o| !o.is_empty());
        let (source, name) = (text(&r.source)?, text(&r.source_name)?);
        let (outcome, problem) = (r.outcome.map(word).transpose()?, r.problem.map(word).transpose()?);
        c.prepare_cached(
            "INSERT INTO runs(id, source, source_name, revision, origin, input, started, finished, outcome, problem, page, whole,
                asked_with)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
        )
        .and_then(|mut s| {
            s.execute(params![
                r.id.0, source, name, r.revision, origin, input, started, r.finished, outcome, problem, r.page, whole, with
            ])
        })
        .map_err(db)?;
    }

    let mut replies = HashMap::new();
    for r in &data.replies {
        let body = r.body()?;
        sound(body.len() as u64 <= MAX_REPLY)?;
        sound(replies.insert(r.id, save_reply(c, &body)?).is_none())?;
    }

    for n in &data.captures {
        known(&n.entity)?;
        sound(n.run.is_none_or(|r| runs.contains(&r)) && (n.picture.is_some() || n.text.is_some()))?;
        sound(page_address(&n.page).as_ref() == Some(&n.page))?;
        sound(tidy(&n.title) == n.title && n.title.len() <= 4096)?;
        sound(n.hash.len() == 64 && n.hash.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')))?;
        let body = |id: Option<i64>| {
            id.map(|id| replies.get(&id).copied().ok_or(CaseError::BadExport))
                .transpose()
        };
        c.execute(
            "INSERT INTO captures(entity, run, page, title, at, way, picture, text, hash)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                n.entity.0,
                n.run.map(|r| r.0),
                n.page,
                n.title,
                moment(n.at)?,
                word(n.way)?,
                body(n.picture)?,
                body(n.text)?,
                n.hash
            ],
        )
        .map_err(db)?;
    }

    // Claims are stored in the order they were learned.
    let mut claims: Vec<(About, &ClaimData)> = Vec::new();
    for e in &data.entities {
        claims.extend(e.claims.iter().map(|c| ((Some(e.id.0), None), c)));
    }
    for l in &data.links {
        known(&l.from)?;
        known(&l.to)?;
        sound(l.id.0 > 0 && !l.claims.is_empty() && text(&l.relation)? == l.relation)?;
        c.prepare_cached("INSERT INTO links(id, from_id, to_id, relation) VALUES(?1, ?2, ?3, ?4)")
            .and_then(|mut s| s.execute(params![l.id.0, l.from.0, l.to.0, l.relation]))
            .map_err(db)?;
        claims.extend(l.claims.iter().map(|c| ((None, Some(l.id.0)), c)));
    }
    claims.sort_by_key(|(_, c)| c.fetched_at);
    for (about, said) in claims {
        insert_claim(c, about, said, &runs, &replies)?;
    }

    for m in &data.merges {
        sound(kinds.contains_key(&m.kept) && kinds.get(&m.kept) == kinds.get(&m.merged))?;
        c.execute(
            "INSERT INTO merges(kept, merged, reason, at) VALUES(?1, ?2, ?3, ?4)",
            params![m.kept.0, m.merged.0, tidy(&m.reason), moment(m.at)?],
        )
        .map_err(db)?;
    }
    sound(data.merges_end())?;

    for e in &data.entities {
        for t in &e.tags {
            sound(text(t)? == *t)?;
            c.prepare_cached("INSERT INTO tags(entity, tag) VALUES(?1, ?2)")
                .and_then(|mut s| s.execute(params![e.id.0, t]))
                .map_err(db)?;
        }
        for n in &e.notes {
            sound(!n.text.trim().is_empty() && n.text.len() <= 1 << 20)?;
            c.prepare_cached("INSERT INTO notes(entity, text, at) VALUES(?1, ?2, ?3)")
                .and_then(|mut s| s.execute(params![e.id.0, n.text, n.at]))
                .map_err(db)?;
            moment(n.at)?;
        }
        reindex(c, e.id.0)?;
    }

    for d in &data.dismissals {
        known(&d.about)?;
        sound(text(&d.rule)? == d.rule && text(&d.reason)? == d.reason)?;
        c.execute(
            "INSERT INTO dismissals(entity, rule, reason, size, at) VALUES(?1, ?2, ?3, ?4, ?5)",
            params![d.about.0, d.rule, d.reason, d.count, moment(d.at)?],
        )
        .map_err(db)?;
    }

    for a in &data.apart {
        known(&a.one)?;
        known(&a.other)?;
        sound(tidy(&a.reason) == a.reason && a.reason.len() <= 4096)?;
        let (one, other) = (a.one.min(a.other), a.one.max(a.other));
        c.execute(
            "INSERT INTO apart(one, other, reason, at) VALUES(?1, ?2, ?3, ?4)",
            params![one.0, other.0, a.reason, moment(a.at)?],
        )
        .map_err(db)?;
    }

    for (g, id) in data.graphs.iter().zip(1_i64..) {
        if id == 1 {
            sound(g.name.is_empty())?;
        } else {
            sound(text(&g.name)? == g.name)?;
            c.execute("INSERT INTO graphs(id, name) VALUES(?1, ?2)", params![id, g.name])
                .map_err(db)?;
        }
        for Position { entity, x, y, pinned } in &g.positions {
            known(entity)?;
            sound(x.is_finite() && y.is_finite())?;
            c.prepare_cached(
                "INSERT INTO graph_items(graph, entity, x, y, pinned) VALUES(?1, ?2, ?3, ?4, ?5)",
            )
            .and_then(|mut s| s.execute(params![id, entity.0, x, y, pinned]))
            .map_err(db)?;
        }
    }
    if let Some(report) = &data.report {
        let links: HashSet<LinkId> = data.links.iter().map(|l| l.id).collect();
        let within = |id: i64, all: usize| usize::try_from(id).is_ok_and(|id| (1..=all).contains(&id));
        let same = report.clone().renumbered(&Renumber {
            entity: &|id| kinds.contains_key(&id).then_some(id),
            link: &|id| links.contains(&id).then_some(id),
            capture: &|id| within(id.0, data.captures.len()).then_some(id),
            run: &|id| runs.contains(&id).then_some(id),
            graph: &|id| within(id.0, data.graphs.len()).then_some(id),
        });
        sound(same == *report)?;
        write_report(c, same)?;
    }
    Ok(())
}

fn insert_claim(
    c: &Connection,
    about: About,
    said: &ClaimData,
    runs: &HashSet<RunId>,
    replies: &HashMap<i64, i64>,
) -> Result<()> {
    let property = match (&said.property, &said.value) {
        (Some(name), Some(value)) => Some(Property::new(name, value).ok_or(CaseError::BadExport)?),
        (None, None) => None,
        _ => return Err(CaseError::BadExport),
    };
    let from_run = said.run.is_some();
    sound(said.run.is_none_or(|r| runs.contains(&r)))?;
    sound(match said.maker {
        Maker::Source => from_run,
        Maker::User => !from_run,
        Maker::Derived => true,
    })?;
    sound(property.is_some() || !said.verdict)?;
    // Shares are the only property of a link.
    sound(match &property {
        Some(p) if about.0.is_none() => {
            p.name == SHARE && Share::parse(&p.value).is_some_and(|s| s.to_string() == p.value)
        }
        _ => true,
    })?;
    // Presence markers are only valid for entities, and only from the user.
    sound(
        said.confidence.is_some() || (said.maker == Maker::User && property.is_none() && about.0.is_some()),
    )?;
    for at in [said.from, said.to].into_iter().flatten() {
        moment(at)?;
    }
    let reply = match said.reply {
        Some(id) => {
            sound(from_run)?;
            Some(*replies.get(&id).ok_or(CaseError::BadExport)?)
        }
        None => None,
    };
    let row = claim(
        about.0,
        about.1,
        property.as_ref().map(|p| (p.name.as_str(), p.value.as_str())),
        &word(said.maker)?,
        said.run.map(|r| r.0),
        said.confidence.map_or(0, confidence_number),
        period(said.period())?,
        moment(said.fetched_at)?,
        reply,
        said.verdict,
    );
    insert_untracked(c, &row)?;
    Ok(())
}
