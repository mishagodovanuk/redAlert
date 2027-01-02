//! Queries. Merges are resolved here and invisible to callers.

use crate::{Result, act::parse, case::unpack, db};
use osint_engine::{
    About, Apart, CaptureContent, CaseDetails, CaseError, CaseInfo, Dated, Dismissal, GRAPH_SOURCE, Label,
    LabelBy, Merged, Part, Position, Report, RunClaim, Stated, capture_proof, picture_to_show,
};
use osint_model::{
    AskedWith, CaptureId, CaptureRow, CaptureWay, ClaimId, ClaimRow, Confidence, Entity, EntityDetails,
    EntityId, EntityRow, EntityType, GraphId, GraphRow, LinkId, LinkRow, Maker, MergeId, MergeRow,
    NOT_USED_BY_MANY, NoteId, NoteRow, Outcome, Period, RunId, RunRow, Support, USED_BY_MANY, Within, fold,
};
use rusqlite::{Connection, OptionalExtension, Params, Row, params};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};

/// `top` maps a merged entity to the visible one.
pub(crate) const TOP: &str = "WITH RECURSIVE
    up(id, root) AS (SELECT merged, kept FROM merges
        UNION SELECT up.id, m.kept FROM up JOIN merges m ON m.merged = up.root),
    top(id, root) AS (SELECT id, root FROM up WHERE root NOT IN (SELECT merged FROM merges))";
/// Confidence 0 only keeps an entity visible and doesn't count as a source. Claims without a run belong to
/// the user, and derived ones don't add support.
const SUPPORT: &str = "max(c.confidence),
    count(DISTINCT CASE WHEN c.confidence > 0 THEN ifnull(r.source, 'user') END),
    count(DISTINCT CASE WHEN c.confidence > 0 THEN coalesce(r.origin, r.source, 'user') END)";
/// The user's latest entry wins. Otherwise one source is enough.
fn shared_sql() -> String {
    let said = format!("c.property = '{USED_BY_MANY}' AND c.confidence > 0");
    let yes = format!("lower(c.value) <> '{NOT_USED_BY_MANY}'");
    format!(
        "ifnull(max(CASE WHEN {said} AND c.maker = 'user' THEN c.id * 2 + ({yes}) END) % 2,
            ifnull(max(CASE WHEN {said} THEN {yes} END), 0))"
    )
}
const ACTIVE: &str = "ifnull(r.withdrawn, 0) = 0";

/// `only` restricts the scanned records, `filter` the result rows.
fn entities_sql(only: &str, filter: &str) -> String {
    format!(
        "{TOP}, seen AS (SELECT ifnull(t.root, e.id) AS id, {SUPPORT}, {}
            FROM entities e JOIN claims c ON c.entity = e.id LEFT JOIN runs r ON r.id = c.run LEFT JOIN top t ON t.id = e.id
            WHERE e.deleted = 0 AND {ACTIVE} {only} GROUP BY 1),
         noted AS (SELECT ifnull(t.root, n.entity) AS id, count(*) AS n FROM notes n LEFT JOIN top t ON t.id = n.entity GROUP BY 1),
         tagged AS (SELECT ifnull(t.root, g.entity) AS id, count(DISTINCT g.tag) AS n
            FROM tags g LEFT JOIN top t ON t.id = g.entity GROUP BY 1)
         SELECT seen.*, e.type, e.value, e.display, ifnull(noted.n, 0), ifnull(tagged.n, 0)
            FROM seen JOIN entities e ON e.id = seen.id
            LEFT JOIN noted ON noted.id = seen.id LEFT JOIN tagged ON tagged.id = seen.id {filter}",
        shared_sql()
    )
}

fn links_sql(only: &str, filter: &str) -> String {
    format!(
        "{TOP}, seen AS (SELECT l.id AS id, {SUPPORT}, ifnull(a.root, l.from_id) AS f, ifnull(b.root, l.to_id) AS t, l.relation,
                l.from_id = l.to_id AS self
            FROM links l JOIN claims c ON c.link = l.id LEFT JOIN runs r ON r.id = c.run
            JOIN entities x ON x.id = l.from_id JOIN entities y ON y.id = l.to_id
            LEFT JOIN top a ON a.id = l.from_id LEFT JOIN top b ON b.id = l.to_id
            WHERE l.deleted = 0 AND x.deleted = 0 AND y.deleted = 0 AND {ACTIVE} {only} GROUP BY l.id)
         SELECT * FROM seen WHERE (f <> t OR self) {filter}"
    )
}

pub(crate) fn confidence(n: i64) -> Confidence {
    match n {
        3 => Confidence::Confirmed,
        2 => Confidence::Likely,
        _ => Confidence::Possible,
    }
}

pub(crate) const fn confidence_number(c: Confidence) -> i64 {
    match c {
        Confidence::Possible => 1,
        Confidence::Likely => 2,
        Confidence::Confirmed => 3,
    }
}

fn support(r: &Row<'_>) -> rusqlite::Result<Support> {
    Ok(Support {
        confidence: confidence(r.get(1)?),
        sources: r.get(2)?,
        origins: r.get(3)?,
    })
}

fn collect<T, P: Params>(
    c: &Connection,
    sql: &str,
    args: P,
    read: impl FnMut(&Row<'_>) -> rusqlite::Result<T>,
) -> Result<Vec<T>> {
    c.prepare_cached(sql)
        .and_then(|mut s| s.query_map(args, read)?.collect())
        .map_err(db)
}

fn entity_rows<P: Params>(c: &Connection, only: &str, filter: &str, args: P) -> Result<Vec<EntityRow>> {
    let raw = collect(c, &entities_sql(only, filter), args, |r| {
        Ok((
            r.get(0)?,
            support(r)?,
            r.get::<_, String>(5)?,
            r.get(6)?,
            r.get(7)?,
            (r.get(8)?, r.get(9)?, r.get(4)?),
        ))
    })?;
    raw.into_iter()
        .map(|(id, support, kind, value, display, (notes, tags, shared))| {
            let kind = EntityType::try_from(kind).map_err(|_| CaseError::Damaged)?;
            Ok(EntityRow {
                id: EntityId(id),
                kind,
                value,
                display,
                support,
                notes,
                tags,
                shared,
            })
        })
        .collect()
}

fn link_rows<P: Params>(c: &Connection, only: &str, filter: &str, args: P) -> Result<Vec<LinkRow>> {
    collect(c, &links_sql(only, filter), args, |r| {
        Ok(LinkRow {
            id: LinkId(r.get(0)?),
            support: support(r)?,
            from: EntityId(r.get(4)?),
            to: EntityId(r.get(5)?),
            relation: r.get(6)?,
        })
    })
}

pub(crate) fn entities(c: &Connection, after: Option<EntityId>, limit: u32) -> Result<Vec<EntityRow>> {
    entity_rows(
        c,
        "",
        "WHERE seen.id > ?1 ORDER BY seen.id LIMIT ?2",
        params![after.map_or(0, |i| i.0), limit],
    )
}

pub(crate) fn links(c: &Connection, after: Option<LinkId>, limit: u32) -> Result<Vec<LinkRow>> {
    link_rows(
        c,
        "",
        "AND id > ?1 ORDER BY id LIMIT ?2",
        params![after.map_or(0, |i| i.0), limit],
    )
}

/// Period from four columns starting at `at`.
pub(crate) fn period(r: &Row<'_>, at: usize) -> rusqlite::Result<Period> {
    let within = |n: i64| match n {
        1 => Some(Within::Month),
        2 => Some(Within::Year),
        _ => None,
    };
    Ok(Period {
        from: r.get(at)?,
        to: r.get(at + 1)?,
        from_within: within(r.get(at + 2)?),
        to_within: within(r.get(at + 3)?),
    })
}

/// Claims with a period or a value that may be a date.
pub(crate) fn dated(c: &Connection, after: Option<ClaimId>, limit: u32) -> Result<Vec<Dated>> {
    let sql = format!(
        "{TOP} SELECT c.id, CASE WHEN c.entity IS NOT NULL THEN ifnull(t.root, c.entity) END, c.link,
                CASE WHEN c.link IS NULL THEN c.property END, CASE WHEN c.link IS NULL THEN c.value END,
                c.valid_from, c.valid_to, c.from_within, c.to_within
            FROM claims c LEFT JOIN runs r ON r.id = c.run
            LEFT JOIN entities e ON e.id = c.entity LEFT JOIN top t ON t.id = c.entity
            LEFT JOIN links l ON l.id = c.link
            LEFT JOIN entities x ON x.id = l.from_id LEFT JOIN entities y ON y.id = l.to_id
            LEFT JOIN top a ON a.id = l.from_id LEFT JOIN top b ON b.id = l.to_id
            WHERE c.id > ?1 AND c.confidence > 0 AND {ACTIVE}
                AND (c.valid_from IS NOT NULL OR c.valid_to IS NOT NULL OR trim(c.value) GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-*'
                    OR (length(c.value) <= 40 AND c.value GLOB '*[0-9][0-9][0-9][0-9]*'))
                AND (e.deleted = 0 OR (l.deleted = 0 AND x.deleted = 0 AND y.deleted = 0
                    AND (ifnull(a.root, l.from_id) <> ifnull(b.root, l.to_id) OR l.from_id = l.to_id)))
            ORDER BY c.id LIMIT ?2"
    );
    collect(c, &sql, params![after.map_or(0, |i| i.0), limit], |r| {
        Ok(Dated {
            id: ClaimId(r.get(0)?),
            entity: r.get::<_, Option<i64>>(1)?.map(EntityId),
            link: r.get::<_, Option<i64>>(2)?.map(LinkId),
            property: r.get(3)?,
            value: r.get(4)?,
            period: period(r, 5)?,
        })
    })
}

pub(crate) fn stated(c: &Connection, properties: &[&str]) -> Result<Vec<Stated>> {
    // Only wildcards need a full scan.
    let named = if properties.iter().any(|p| p.contains('*')) {
        "EXISTS(SELECT 1 FROM json_each(?1) WHERE c.property GLOB value)"
    } else {
        "c.property IN (SELECT value FROM json_each(?1))"
    };
    let sql = format!(
        "{TOP} SELECT ifnull(t.root, c.entity), c.property, c.value, c.confidence, c.maker = 'user'
            FROM claims c JOIN entities e ON e.id = c.entity LEFT JOIN runs r ON r.id = c.run LEFT JOIN top t ON t.id = c.entity
            WHERE {named} AND c.value IS NOT NULL AND c.confidence > 0
                AND e.deleted = 0 AND {ACTIVE} ORDER BY c.id"
    );
    let names = serde_json::to_string(properties).map_err(|_| CaseError::Damaged)?;
    collect(c, &sql, [names], |r| {
        Ok(Stated {
            entity: EntityId(r.get(0)?),
            property: r.get(1)?,
            value: r.get(2)?,
            confidence: confidence(r.get(3)?),
            by_user: r.get(4)?,
        })
    })
}

pub(crate) fn labels(c: &Connection, by: LabelBy) -> Result<Vec<Label>> {
    let sql = match by {
        LabelBy::Tag => format!(
            "{TOP}, seen AS (SELECT DISTINCT ifnull(t.root, e.id) AS id
                FROM entities e JOIN claims c ON c.entity = e.id LEFT JOIN runs r ON r.id = c.run LEFT JOIN top t ON t.id = e.id
                WHERE e.deleted = 0 AND {ACTIVE})
             SELECT g.tag, s.id, min(g.id) AS first
                FROM tags g LEFT JOIN top t ON t.id = g.entity JOIN seen s ON s.id = ifnull(t.root, g.entity)
                GROUP BY 1, 2 ORDER BY first"
        ),
        // Keep in sync with `SUPPORT`.
        LabelBy::Source => format!(
            "{TOP} SELECT r.source, ifnull(t.root, e.id), min(c.id) AS first
                FROM entities e JOIN claims c ON c.entity = e.id LEFT JOIN runs r ON r.id = c.run LEFT JOIN top t ON t.id = e.id
                WHERE e.deleted = 0 AND c.confidence > 0 AND {ACTIVE} GROUP BY 1, 2 ORDER BY first"
        ),
    };
    let rows = collect(c, &sql, [], |r| {
        Ok((r.get::<_, Option<String>>(0)?, EntityId(r.get(1)?)))
    })?;
    // Sources may have been renamed between runs, use the latest name.
    let names: HashMap<String, String> = match by {
        LabelBy::Tag => HashMap::new(),
        LabelBy::Source => collect(c, "SELECT source, source_name FROM runs ORDER BY id", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?
        .into_iter()
        .collect(),
    };
    let mut labels: Vec<Label> = Vec::new();
    let mut known = HashMap::new();
    for (id, entity) in rows {
        let at = *known.entry(id.clone()).or_insert(labels.len());
        if let Some(l) = labels.get_mut(at) {
            l.members.push(entity);
        } else {
            labels.push(Label {
                name: id.as_ref().map(|i| names.get(i).unwrap_or(i).clone()),
                id,
                members: vec![entity],
            });
        }
    }
    Ok(labels)
}

/// Visible entity of a merge group.
pub(crate) fn visible(c: &Connection, id: EntityId) -> Result<EntityRow> {
    let root: i64 = c
        .query_row(
            &format!("{TOP} SELECT ifnull((SELECT root FROM top WHERE id = ?1), ?1)"),
            [id.0],
            |r| r.get(0),
        )
        .map_err(db)?;
    entity_rows(
        c,
        "AND e.id IN (SELECT value FROM json_each(?1))",
        "",
        [id_list(&members(c, EntityId(root))?)],
    )?
    .pop()
    .ok_or(CaseError::NotFound)
}

pub(crate) fn rows(c: &Connection, ids: &[EntityId]) -> Result<Vec<EntityRow>> {
    let ids: Vec<i64> = ids.iter().map(|i| i.0).collect();
    let only = "AND ifnull(t.root, e.id) IN (SELECT ifnull(x.root, j.value) FROM json_each(?1) j LEFT JOIN top x ON x.id = j.value)";
    entity_rows(c, only, "", [id_list(&ids)])
}

/// All members of a merge group.
pub(crate) fn members(c: &Connection, root: EntityId) -> Result<Vec<i64>> {
    collect(
        c,
        &format!("{TOP} SELECT ?1 UNION SELECT id FROM top WHERE root = ?1"),
        [root.0],
        |r| r.get(0),
    )
}

/// A root and everything merged into it, the root first.
pub(crate) fn parts(c: &Connection, id: EntityId) -> Result<Vec<(EntityId, Entity)>> {
    let root = visible(c, id)?.id;
    let rows = collect(
        c,
        "SELECT id, type, value, display FROM entities WHERE id IN (SELECT value FROM json_each(?1))
         ORDER BY id <> ?2, id",
        params![id_list(&members(c, root)?), root.0],
        |r| {
            let row: (i64, String, String, String) = (r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?);
            Ok(row)
        },
    )?;
    rows.into_iter()
        .map(|(id, kind, value, display)| {
            let kind = kind.try_into().map_err(|_| CaseError::Damaged)?;
            let entity = Entity::stored(kind, &value, &display).map_err(|_| CaseError::Damaged)?;
            Ok((EntityId(id), entity))
        })
        .collect()
}

pub(crate) fn with_text(with: Option<&AskedWith>) -> Result<Option<String>> {
    with.map(|w| serde_json::to_string(w).map_err(|_| CaseError::Damaged))
        .transpose()
}

pub(crate) fn with(r: &Row<'_>, at: usize) -> rusqlite::Result<Option<AskedWith>> {
    let text: Option<String> = r.get(at)?;
    // Unreadable ones are left out, so a damaged note doesn't hide the evidence.
    Ok(text.and_then(|t| serde_json::from_str(&t).ok()))
}

/// Newest first, which also decides between two dismissals after a merge.
pub(crate) fn dismissals(c: &Connection) -> Result<Vec<Dismissal>> {
    let sql = format!(
        "{TOP} SELECT d.rule, ifnull(t.root, d.entity), d.reason, d.size, d.at
         FROM dismissals d LEFT JOIN top t ON t.id = d.entity ORDER BY d.at DESC, d.id DESC"
    );
    let mut all = collect(c, &sql, [], |r| {
        Ok(Dismissal {
            rule: r.get(0)?,
            about: EntityId(r.get(1)?),
            reason: r.get(2)?,
            count: r.get(3)?,
            at: r.get(4)?,
        })
    })?;
    let mut seen = HashSet::new();
    all.retain(|d| seen.insert((d.rule.clone(), d.about)));
    Ok(all)
}

/// Newest first. Pairs that were merged later are skipped.
pub(crate) fn apart(c: &Connection) -> Result<Vec<Apart>> {
    let sql = format!(
        "{TOP} SELECT ifnull(a.root, p.one) AS x, ifnull(b.root, p.other) AS y, p.reason, p.at
         FROM apart p LEFT JOIN top a ON a.id = p.one LEFT JOIN top b ON b.id = p.other
         WHERE x <> y ORDER BY p.at DESC, p.id DESC"
    );
    let mut all = collect(c, &sql, [], |r| {
        let (x, y): (i64, i64) = (r.get(0)?, r.get(1)?);
        Ok(Apart {
            one: EntityId(x.min(y)),
            other: EntityId(x.max(y)),
            reason: r.get(2)?,
            at: r.get(3)?,
        })
    })?;
    let mut seen = HashSet::new();
    all.retain(|a| seen.insert((a.one, a.other)));
    Ok(all)
}

pub(crate) fn merged(c: &Connection) -> Result<Vec<Merged>> {
    let sql = format!(
        "{TOP} SELECT t.root, e.value, e.display FROM top t JOIN entities e ON e.id = t.id
         WHERE e.deleted = 0 ORDER BY e.id"
    );
    collect(c, &sql, [], |r| {
        Ok(Merged {
            into: EntityId(r.get(0)?),
            value: r.get(1)?,
            display: r.get(2)?,
        })
    })
}

/// Ids as a JSON array, to bind any number of them as one parameter.
fn id_list(ids: &[i64]) -> String {
    format!("{ids:?}")
}

fn claims(c: &Connection, column: &str, ids: &str) -> Result<Vec<ClaimRow>> {
    let sql = format!(
        "SELECT c.id, c.property, c.value, c.maker, r.source_name, r.origin, c.run, c.confidence, c.valid_from, c.valid_to, c.from_within, c.to_within,
            c.fetched, c.reply IS NOT NULL, c.verdict, r.page,
            c.reply IS NULL AND COALESCE(substr(r.source, 1, {}) = '{GRAPH_SOURCE}', 0),
            (SELECT max(id) FROM captures WHERE run = c.run), r.asked_with
         FROM claims c LEFT JOIN runs r ON r.id = c.run
         WHERE c.{column} IN (SELECT value FROM json_each(?1)) AND c.confidence > 0 AND {ACTIVE}
         ORDER BY c.confidence DESC, c.id",
        GRAPH_SOURCE.len()
    );
    collect(c, &sql, [ids], |r| {
        Ok(ClaimRow {
            id: ClaimId(r.get(0)?),
            property: r.get(1)?,
            value: r.get(2)?,
            maker: match r.get_ref(3)?.as_str()? {
                "user" => Maker::User,
                "derived" => Maker::Derived,
                _ => Maker::Source,
            },
            source: r.get(4)?,
            origin: r.get(5)?,
            run: r.get::<_, Option<i64>>(6)?.map(RunId),
            confidence: confidence(r.get(7)?),
            period: period(r, 8)?,
            fetched_at: r.get(12)?,
            has_reply: r.get(13)?,
            verdict: r.get(14)?,
            page: r.get(15)?,
            imported: r.get(16)?,
            capture: r.get::<_, Option<i64>>(17)?.map(CaptureId),
            asked_with: with(r, 18)?,
        })
    })
}

pub(crate) fn claim(c: &Connection, id: ClaimId) -> Result<ClaimRow> {
    claims(c, "id", &id_list(&[id.0]))?
        .pop()
        .ok_or(CaseError::NotFound)
}

pub(crate) fn link_claims(c: &Connection, id: LinkId) -> Result<Vec<ClaimRow>> {
    if link_rows(c, "AND l.id = ?1", "", [id.0])?.is_empty() {
        return Err(CaseError::NotFound);
    }
    claims(c, "link", &format!("[{}]", id.0))
}

/// Same for many links. Hidden links return nothing.
pub(crate) fn claims_of_links(c: &Connection, ids: &[LinkId]) -> Result<Vec<(LinkId, ClaimRow)>> {
    let shown = link_rows(
        c,
        "AND l.id IN (SELECT value FROM json_each(?1))",
        "",
        [id_list(&ids.iter().map(|i| i.0).collect::<Vec<_>>())],
    )?;
    let shown: Vec<_> = shown.iter().map(|l| l.id.0).collect();
    let about = collect(
        c,
        "SELECT id, link FROM claims WHERE link IN (SELECT value FROM json_each(?1))",
        [id_list(&shown)],
        |r| Ok((ClaimId(r.get(0)?), LinkId(r.get(1)?))),
    )?;
    let about: HashMap<_, _> = about.into_iter().collect();
    let all = claims(c, "link", &id_list(&shown))?.into_iter();
    Ok(all.filter_map(|row| Some((*about.get(&row.id)?, row))).collect())
}

const CAPTURE: &str =
    "id, entity, run, page, title, at, way, hash, picture, text, picture IS NOT NULL, text IS NOT NULL";

fn capture_row(r: &Row<'_>) -> rusqlite::Result<CaptureRow> {
    Ok(CaptureRow {
        id: CaptureId(r.get(0)?),
        entity: EntityId(r.get(1)?),
        run: r.get::<_, Option<i64>>(2)?.map(RunId),
        page: r.get(3)?,
        title: r.get(4)?,
        at: r.get(5)?,
        way: match r.get_ref(6)?.as_str()? {
            "browser" => CaptureWay::Browser,
            _ => CaptureWay::Hand,
        },
        hash: r.get(7)?,
        has_picture: r.get(10)?,
        has_text: r.get(11)?,
    })
}

/// Loads a blob and verifies its hash. `None` if it was altered.
fn part(c: &Connection, id: Option<i64>) -> Result<(Option<Part>, Option<Vec<u8>>)> {
    let Some(id) = id else { return Ok((None, None)) };
    let sql = "SELECT hash, size, body FROM replies WHERE id = ?1";
    let (hash, size, body): (Vec<u8>, i64, Vec<u8>) = c
        .query_row(sql, [id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .map_err(db)?;
    let same = unpack(&body, &hash)
        .ok()
        .filter(|b| i64::try_from(b.len()) == Ok(size));
    let part = Part {
        hash: hex(&hash),
        size: size.try_into().unwrap_or(0),
    };
    Ok((Some(part), same))
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    bytes.iter().fold(String::new(), |mut out, b| {
        let _ = write!(out, "{b:02x}");
        out
    })
}

pub(crate) fn captures(c: &Connection) -> Result<Vec<CaptureRow>> {
    // Captures stay with their entity, even after a merge.
    let sql = format!("{TOP} SELECT id, root FROM top");
    let roots = collect(c, &sql, [], |r| Ok((EntityId(r.get(0)?), EntityId(r.get(1)?))))?;
    let roots: HashMap<EntityId, EntityId> = roots.into_iter().collect();
    let shown: HashSet<EntityId> = entities(c, None, u32::MAX)?.iter().map(|e| e.id).collect();
    let sql = format!("SELECT {CAPTURE} FROM captures ORDER BY at DESC, id DESC");
    let mut all = collect(c, &sql, [], capture_row)?;
    all.retain_mut(|c| {
        c.entity = roots.get(&c.entity).copied().unwrap_or(c.entity);
        shown.contains(&c.entity)
    });
    Ok(all)
}

pub(crate) fn reply_hashes(c: &Connection, ids: &[ClaimId]) -> Result<Vec<(ClaimId, String)>> {
    let ids = id_list(&ids.iter().map(|id| id.0).collect::<Vec<_>>());
    collect(
        c,
        "SELECT c.id, r.hash FROM claims c JOIN replies r ON r.id = c.reply
         WHERE c.id IN (SELECT value FROM json_each(?1))",
        [ids],
        |r| Ok((ClaimId(r.get(0)?), hex(r.get_ref(1)?.as_blob()?))),
    )
}

pub(crate) fn capture(c: &Connection, id: CaptureId) -> Result<CaptureContent> {
    let sql = format!("SELECT {CAPTURE} FROM captures WHERE id = ?1");
    let (row, picture, text): (CaptureRow, Option<i64>, Option<i64>) = c
        .query_row(&sql, [id.0], |r| Ok((capture_row(r)?, r.get(8)?, r.get(9)?)))
        .map_err(db)?;
    visible(c, row.entity)?;
    let (picture, picture_body) = part(c, picture)?;
    let (text, text_body) = part(c, text)?;
    let proof = capture_proof(
        &row.page,
        &row.title,
        row.at,
        row.way,
        picture.as_ref(),
        text.as_ref(),
    );
    // The file may be untrusted, so check the picture again.
    let shown = picture_body.as_deref().and_then(picture_to_show);
    let words = text_body.and_then(|b| String::from_utf8(b).ok());
    Ok(CaptureContent {
        unchanged: hex(&Sha256::digest(&proof)) == row.hash
            && shown.is_some() == picture.is_some()
            && words.is_some() == text.is_some(),
        row,
        picture: shown,
        text: words,
        proof,
    })
}

pub(crate) fn details(c: &Connection, id: EntityId) -> Result<EntityDetails> {
    let entity = visible(c, id)?;
    let ids = id_list(&members(c, entity.id)?);
    let merged_ids = "IN (SELECT value FROM json_each(?1))";
    Ok(EntityDetails {
        claims: claims(c, "entity", &ids)?,
        links: link_rows(
            c,
            "AND l.id IN (SELECT id FROM links WHERE from_id IN (SELECT value FROM json_each(?1))
                UNION SELECT id FROM links WHERE to_id IN (SELECT value FROM json_each(?1)))",
            "ORDER BY id",
            [&ids],
        )?,
        notes: collect(
            c,
            &format!("SELECT id, text, at FROM notes WHERE entity {merged_ids} ORDER BY id"),
            [&ids],
            |r| {
                Ok(NoteRow {
                    id: NoteId(r.get(0)?),
                    text: r.get(1)?,
                    at: r.get(2)?,
                })
            },
        )?,
        tags: collect(
            c,
            &format!("SELECT DISTINCT tag FROM tags WHERE entity {merged_ids} ORDER BY tag"),
            [&ids],
            |r| r.get(0),
        )?,
        merges: collect(
            c,
            &format!(
                "SELECT m.id, m.merged, e.display, m.reason FROM merges m JOIN entities e ON e.id = m.merged
                 WHERE m.merged {merged_ids} ORDER BY m.id"
            ),
            [&ids],
            |r| {
                Ok(MergeRow {
                    id: MergeId(r.get(0)?),
                    merged: EntityId(r.get(1)?),
                    display: r.get(2)?,
                    reason: r.get(3)?,
                })
            },
        )?,
        looks: run_rows(
            c,
            // Run ids are chronological.
            "WHERE id IN (SELECT max(id) FROM runs WHERE input IN (SELECT value FROM json_each(?1))
                AND finished IS NOT NULL AND withdrawn = 0 GROUP BY source, asked_with)
             ORDER BY id DESC",
            [&ids],
        )?,
        captures: collect(
            c,
            &format!("SELECT {CAPTURE} FROM captures WHERE entity {merged_ids} ORDER BY id DESC"),
            [&ids],
            capture_row,
        )?,
        entity,
    })
}

pub(crate) fn search(c: &Connection, text: &str, limit: u32) -> Result<Vec<EntityRow>> {
    // Quote every word, so that input can't contain FTS5 operators.
    let query: Vec<String> = fold(text)
        .split_whitespace()
        .filter(|w| w.chars().any(char::is_alphanumeric))
        .map(|w| format!("\"{}\"*", w.replace('"', "\"\"")))
        .collect();
    if query.is_empty() {
        return Ok(Vec::new());
    }
    entity_rows(c, "", "JOIN (SELECT ifnull(t.root, s.rowid) AS id, min(s.rank) AS best FROM search s LEFT JOIN top t ON t.id = s.rowid
            WHERE s.search MATCH ?1 GROUP BY 1) hit ON hit.id = seen.id
         ORDER BY hit.best, seen.id LIMIT ?2",
        params![query.join(" "), limit],
    )
}

pub(crate) fn graphs(c: &Connection) -> Result<Vec<GraphRow>> {
    collect(c, "SELECT id, name FROM graphs ORDER BY id", [], |r| {
        Ok(GraphRow {
            id: GraphId(r.get(0)?),
            name: r.get(1)?,
        })
    })
}

pub(crate) fn graph(c: &Connection, id: GraphId) -> Result<String> {
    c.query_row("SELECT name FROM graphs WHERE id = ?1", [id.0], |r| r.get(0))
        .map_err(db)
}

pub(crate) fn looks(c: &Connection, entity: EntityId) -> Result<Vec<RunRow>> {
    let ids = members(c, visible(c, entity)?.id)?;
    run_rows(
        c,
        "WHERE input IN (SELECT value FROM json_each(?1)) AND finished IS NOT NULL AND withdrawn = 0 ORDER BY id DESC",
        [id_list(&ids)],
    )
}

pub(crate) fn run(c: &Connection, id: RunId) -> Result<(RunRow, Vec<RunClaim>)> {
    let row = run_rows(c, "WHERE id = ?1", [id.0])?
        .pop()
        .ok_or(CaseError::NotFound)?;
    // Links between merged entities are hidden.
    let sql = format!(
        "{TOP} SELECT ifnull(t.root, c.entity), c.link, ifnull(a.root, l.from_id), ifnull(b.root, l.to_id), l.relation,
                c.property, c.value, c.valid_from, c.valid_to, c.from_within, c.to_within, c.fetched
            FROM claims c
            LEFT JOIN entities e ON e.id = c.entity LEFT JOIN top t ON t.id = c.entity
            LEFT JOIN links l ON l.id = c.link
            LEFT JOIN entities x ON x.id = l.from_id LEFT JOIN entities y ON y.id = l.to_id
            LEFT JOIN top a ON a.id = l.from_id LEFT JOIN top b ON b.id = l.to_id
            WHERE c.run = ?1 AND c.confidence > 0
                AND (e.deleted = 0 OR (l.deleted = 0 AND x.deleted = 0 AND y.deleted = 0
                    AND (ifnull(a.root, l.from_id) <> ifnull(b.root, l.to_id) OR l.from_id = l.to_id)))
            ORDER BY c.id"
    );
    let claims = collect(c, &sql, [id.0], |r| {
        let about = match r.get::<_, Option<i64>>(1)? {
            None => About::Entity(EntityId(r.get(0)?)),
            Some(link) => About::Link {
                id: LinkId(link),
                from: EntityId(r.get(2)?),
                to: EntityId(r.get(3)?),
                relation: r.get(4)?,
            },
        };
        Ok(RunClaim {
            about,
            property: r.get(5)?,
            value: r.get(6)?,
            period: period(r, 7)?,
            fetched_at: r.get(11)?,
        })
    })?;
    Ok((row, claims))
}

pub(crate) fn run_entities(c: &Connection, run: RunId) -> Result<Vec<EntityId>> {
    c.query_row("SELECT id FROM runs WHERE id = ?1", [run.0], |r| {
        r.get::<_, i64>(0)
    })
    .map_err(db)?;
    let sql = format!(
        "{TOP} SELECT DISTINCT ifnull(t.root, c.entity) FROM claims c LEFT JOIN top t ON t.id = c.entity
         WHERE c.run = ?1 AND c.entity IS NOT NULL ORDER BY 1"
    );
    collect(c, &sql, [run.0], |r| r.get(0).map(EntityId))
}

/// Merged entities use the position of the visible one, or their own if it has none.
pub(crate) fn positions(c: &Connection, id: GraphId) -> Result<Vec<Position>> {
    graph(c, id)?;
    collect(
        c,
        &format!(
            "{TOP}, placed AS (SELECT ifnull(t.root, g.entity) AS shown, g.* FROM graph_items g
                LEFT JOIN top t ON t.id = g.entity WHERE g.graph = ?1),
             ranked AS (SELECT *, row_number() OVER (PARTITION BY shown ORDER BY entity <> shown, entity) AS n FROM placed)
             SELECT shown, x, y, pinned FROM ranked WHERE n = 1 ORDER BY shown"
        ),
        [id.0],
        |r| {
            Ok(Position {
                entity: EntityId(r.get(0)?),
                x: r.get(1)?,
                y: r.get(2)?,
                pinned: r.get(3)?,
            })
        },
    )
}

/// Key in `meta`.
pub(crate) const DETAILS: [&str; 3] = ["purpose", "out_of_scope", "review"];

pub(crate) fn details_of_case(c: &Connection) -> Result<CaseDetails> {
    let sql = "SELECT (SELECT value FROM meta WHERE key = ?1), (SELECT value FROM meta WHERE key = ?2),
                      (SELECT value FROM meta WHERE key = ?3)";
    c.query_row(sql, DETAILS, |r| {
        Ok(CaseDetails {
            purpose: r.get::<_, Option<String>>(0)?.unwrap_or_default(),
            out_of_scope: r.get::<_, Option<String>>(1)?.unwrap_or_default(),
            review: r.get(2)?,
        })
    })
    .map_err(db)
}

/// Key in `meta`.
pub(crate) const REPORT: &str = "report";

pub(crate) fn report(c: &Connection) -> Result<Option<Report>> {
    let text: Option<String> = c
        .query_row("SELECT value FROM meta WHERE key = ?1", [REPORT], |r| r.get(0))
        .optional()
        .map_err(db)?;
    text.map(|t| {
        let report: Report = serde_json::from_str(&t).map_err(|_| CaseError::Damaged)?;
        report.check().map_err(|_| CaseError::Damaged)
    })
    .transpose()
}

pub(crate) fn info(c: &Connection, name: &str, read_only: bool, protected: bool) -> Result<CaseInfo> {
    let count = |sql: &str| {
        c.query_row(&format!("SELECT count(*) FROM ({sql})"), [], |r| r.get(0))
            .map_err(db)
    };
    let next = |sql: &str| {
        let kind: Option<String> = c.query_row(sql, [], |r| r.get(0)).optional().map_err(db)?;
        kind.map(parse).transpose()
    };
    Ok(CaseInfo {
        name: name.to_owned(),
        read_only,
        protected,
        details: details_of_case(c)?,
        entities: count(&entities_sql("", ""))?,
        links: count(&links_sql("", ""))?,
        undo: next("SELECT kind FROM changes WHERE undone = 0 ORDER BY id DESC LIMIT 1")?,
        redo: next("SELECT kind FROM changes WHERE undone = 1 ORDER BY id LIMIT 1")?,
    })
}

pub(crate) fn runs(
    c: &Connection,
    before: Option<RunId>,
    limit: u32,
    only: Option<Outcome>,
) -> Result<Vec<RunRow>> {
    run_rows(
        c,
        "WHERE id < ?1 AND (?3 IS NULL OR coalesce(outcome, 'could_not_check') = ?3) ORDER BY id DESC LIMIT ?2",
        params![
            before.map_or(i64::MAX, |i| i.0),
            limit,
            only.map(crate::act::word).transpose()?
        ],
    )
}

fn run_rows<P: Params>(c: &Connection, filter: &str, args: P) -> Result<Vec<RunRow>> {
    let sql = format!(
        "{TOP} SELECT id, source, source_name, revision, input, started, finished, withdrawn, outcome, problem, page,
            whole, asked_with, ifnull((SELECT root FROM top WHERE top.id = runs.input), input)
         FROM runs {filter}"
    );
    let raw = collect(c, &sql, args, |r| {
        let row = RunRow {
            id: RunId(r.get(0)?),
            source: r.get(1)?,
            source_name: r.get(2)?,
            revision: r.get(3)?,
            input: EntityId(r.get(4)?),
            started: r.get(5)?,
            finished: r.get(6)?,
            withdrawn: r.get(7)?,
            outcome: None,
            problem: None,
            page: r.get(10)?,
            whole: r.get(11)?,
            asked_with: with(r, 12)?,
            entity: EntityId(r.get(13)?),
        };
        Ok((
            row,
            r.get::<_, Option<String>>(8)?,
            r.get::<_, Option<String>>(9)?,
        ))
    })?;
    raw.into_iter()
        .map(|(row, outcome, problem)| {
            Ok(RunRow {
                outcome: outcome.map(parse).transpose()?,
                problem: problem.map(parse).transpose()?,
                ..row
            })
        })
        .collect()
}
