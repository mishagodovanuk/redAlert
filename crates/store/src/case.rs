use crate::{
    Result,
    act::{Act, Mark, Table, claim, insert_untracked, word},
    db,
    exchange::{self, Numbers},
    key::Key,
    read,
    read::confidence_number,
    sound,
};
use flate2::{Compression, read::ZlibDecoder, write::ZlibEncoder};
use osint_engine::{
    Apart, CaptureContent, CaptureKept, Case, CaseData, CaseDetails, CaseError, CaseInfo, ChangeKind, Choice,
    Clock, Dated, Dismissal, Entry, ExportOptions, FileKept, GRAPH_SOURCE, GraphKept, GraphSaved, Label,
    LabelBy, Merged, PageRead, Part, Position, Report, RunClaim, RunStart, Saved, Stated, capture_proof,
};
use osint_model::{
    CaptureId, CaptureRow, ClaimId, ClaimRow, Confidence, Entity, EntityDetails, EntityId, EntityRow,
    Finding, Found, GraphId, GraphRow, LinkId, LinkRow, MergeId, NoteId, Outcome, Period, Problem, Property,
    RunId, RunRow, SHARE, Share, tidy,
};
use rusqlite::{Connection, OptionalExtension, params, types::Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeSet, HashSet},
    fs::File,
    io::{Read, Write},
    path::Path,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

const MAX_DETAIL: usize = 1 << 14;
/// 9999-12-31T23:59:59.999Z
const LAST_DAY: i64 = 253_402_300_799_999;
/// Also limits decompression of stored replies.
pub(crate) const MAX_REPLY: u64 = 64 << 20;

/// Open case file with one writer and one reader connection, so reads don't wait for writes.
pub struct SqliteCase {
    name: String,
    // Field order matters: the writer is dropped last and checkpoints the WAL.
    reader: Option<Mutex<Connection>>,
    writer: Option<Mutex<Connection>>,
    clock: Arc<dyn Clock>,
    protected: bool,
    /// Lock for writing or reading. Released by the OS even after a crash.
    _lock: Option<File>,
}

impl std::fmt::Debug for SqliteCase {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SqliteCase")
            .field("read_only", &self.writer.is_none())
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Copy)]
struct Origin {
    run: Option<i64>,
    fetched: i64,
    reply: Option<i64>,
    /// Entered by the user, which also restores deleted entities.
    by_user: bool,
}

fn locked(m: &Mutex<Connection>) -> MutexGuard<'_, Connection> {
    // Poisoning is harmless, every change is a transaction.
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl SqliteCase {
    /// In-memory case for tests.
    pub fn in_memory(clock: Arc<dyn Clock>) -> Result<Self> {
        let writer = Some(Mutex::new(sound::memory()?));
        Ok(Self {
            name: "memory".to_owned(),
            reader: None,
            writer,
            clock,
            protected: false,
            _lock: None,
        })
    }

    pub fn from_data(clock: Arc<dyn Clock>, data: &CaseData) -> Result<Self> {
        let case = Self::in_memory(clock)?;
        if let Some(writer) = &case.writer {
            exchange::fill(&mut locked(writer), data)?;
        }
        Ok(case)
    }

    /// Opens an inspected file. `lock` is the one for writing or the shared one for reading.
    pub(crate) fn open(
        name: String,
        path: &Path,
        key: Option<&Key>,
        clock: Arc<dyn Clock>,
        writes: bool,
        lock: File,
    ) -> Result<Self> {
        let writer = writes
            .then(|| sound::writer(path, key))
            .transpose()?
            .map(Mutex::new);
        let reader = Some(Mutex::new(sound::reader(path, key)?));
        let case = Self {
            name,
            reader,
            writer,
            clock,
            protected: key.is_some(),
            _lock: Some(lock),
        };
        if case.writer.is_some() {
            case.end_interrupted_runs()?;
        }
        Ok(case)
    }

    /// Runs that were still active when the process died are incomplete.
    fn end_interrupted_runs(&self) -> Result<()> {
        let open: Vec<(i64, bool)> = self.read(|c| {
            c.prepare("SELECT id, EXISTS(SELECT 1 FROM claims WHERE run = runs.id) FROM runs WHERE finished IS NULL")
                .and_then(|mut s| s.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect())
                .map_err(db)
        })?;
        open.into_iter().try_for_each(|(id, has_results)| {
            let outcome = if has_results {
                Outcome::PartlyDone
            } else {
                Outcome::CouldNotCheck
            };
            self.finish_run(RunId(id), outcome, Some(Problem::Interrupted))
        })
    }

    fn read<T>(&self, f: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        let c = locked(
            self.reader
                .as_ref()
                .or(self.writer.as_ref())
                .ok_or(CaseError::NotFound)?,
        );
        // One transaction, so that all queries see the same snapshot.
        let tx = c.unchecked_transaction().map_err(db)?;
        f(&tx)
    }

    fn act<T>(&self, kind: ChangeKind, f: impl FnOnce(&mut Act<'_>) -> Result<T>) -> Result<T> {
        let mut c = locked(self.writer.as_ref().ok_or(CaseError::ReadOnly)?);
        let mut act = Act::begin(&mut c, self.clock.now())?;
        let out = f(&mut act)?;
        act.finish(kind)?;
        Ok(out)
    }
}

/// Removes dismissals for any of the merged entities. Returns whether there were any.
fn forget_dismissal(act: &mut Act<'_>, rule: &str, root: EntityId) -> Result<bool> {
    let mut any = false;
    for m in read::members(&act.tx, root)? {
        let sql = "SELECT id FROM dismissals WHERE rule = ?1 AND entity = ?2";
        let id = act
            .tx
            .query_row(sql, params![rule, m], |r| r.get(0))
            .optional()
            .map_err(db)?;
        if let Some(id) = id {
            act.delete(Table::Dismissals, id)?;
            any = true;
        }
    }
    Ok(any)
}

/// Removes "different" marks between two merge groups. Returns whether there were any.
fn forget_apart(act: &mut Act<'_>, a: EntityId, b: EntityId) -> Result<bool> {
    let mut any = false;
    let (mine, theirs) = (read::members(&act.tx, a)?, read::members(&act.tx, b)?);
    for (x, y) in mine.iter().flat_map(|x| theirs.iter().map(move |y| (x, y))) {
        let sql = "SELECT id FROM apart WHERE one = min(?1, ?2) AND other = max(?1, ?2)";
        let id = act.tx.query_row(sql, [x, y], |r| r.get(0));
        if let Some(id) = id.optional().map_err(db)? {
            act.delete(Table::Apart, id)?;
            any = true;
        }
    }
    Ok(any)
}

pub(crate) fn text(s: &str) -> Result<String> {
    let s = tidy(s);
    if s.is_empty() || s.len() > 4096 {
        Err(CaseError::NotAllowed)
    } else {
        Ok(s)
    }
}

pub(crate) fn period(p: Period) -> Result<Period> {
    if p.is_valid() {
        Ok(p)
    } else {
        Err(CaseError::NotAllowed)
    }
}

fn finished_run(act: &Act<'_>, run: &RunStart, found: bool, page: Option<&str>) -> Result<i64> {
    read::visible(&act.tx, run.input)?;
    run_record(act, run, found, page)
}

/// Variant for an entity that is being created.
fn run_record(act: &Act<'_>, run: &RunStart, found: bool, page: Option<&str>) -> Result<i64> {
    let outcome = word(if found {
        Outcome::Found
    } else {
        Outcome::NothingFound
    })?;
    act.tx
        .execute(
            "INSERT INTO runs(source, source_name, revision, origin, input, started, finished, outcome, page)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?6, ?7, ?8)",
            params![
                run.source,
                run.source_name,
                run.revision,
                run.origin,
                run.input.0,
                act.now,
                outcome,
                page
            ],
        )
        .map_err(db)?;
    Ok(act.tx.last_insert_rowid())
}

fn capture_record(
    act: &mut Act<'_>,
    entity: EntityId,
    run: Option<i64>,
    kept: &CaptureKept,
) -> Result<CaptureId> {
    let keep = |body: Option<&[u8]>| -> Result<(Option<i64>, Option<Part>)> {
        let Some(body) = body else { return Ok((None, None)) };
        let part = Part {
            hash: read::hex(&Sha256::digest(body)),
            size: body.len() as u64,
        };
        Ok((Some(save_reply(&act.tx, body)?), Some(part)))
    };
    let (picture, picture_part) = keep(kept.picture.as_deref())?;
    let (words, text_part) = keep(kept.text.as_deref().map(str::as_bytes))?;
    let at = kept.at.unwrap_or(act.now);
    let proof = capture_proof(
        &kept.page,
        &kept.title,
        at,
        kept.way,
        picture_part.as_ref(),
        text_part.as_ref(),
    );
    let row = vec![
        entity.0.into(),
        run.into(),
        kept.page.as_str().into(),
        kept.title.as_str().into(),
        at.into(),
        word(kept.way)?.into(),
        picture.into(),
        words.into(),
        read::hex(&Sha256::digest(&proof)).into(),
    ];
    act.touched.insert(entity.0);
    act.insert(Table::Captures, row)?
        .map(CaptureId)
        .ok_or(CaseError::NotAllowed)
}

/// Finds or creates an entity record. Visibility comes from its claims.
fn entity_record(act: &mut Act<'_>, e: &Entity, by_user: bool, saved: &mut Saver) -> Result<i64> {
    let (id, deleted): (i64, bool) = act
        .tx
        .prepare_cached(
            "INSERT INTO entities(type, value, display) VALUES(?1, ?2, ?3)
             ON CONFLICT(type, value) DO UPDATE SET deleted = deleted RETURNING id, deleted",
        )
        .and_then(|mut s| {
            s.query_row(params![e.kind().as_str(), e.value(), e.display()], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
        })
        .map_err(db)?;
    if deleted && by_user {
        act.mark(Mark::EntityDeleted, id, false)?;
    } else if deleted && saved.hidden.insert(id) {
        saved.out.hidden += 1;
    }
    if saved.entities.insert(id) {
        saved.out.entities.push(EntityId(id));
    }
    act.touched.insert(id);
    Ok(id)
}

fn link_record(act: &mut Act<'_>, from: i64, to: i64, relation: &str, by_user: bool) -> Result<i64> {
    let relation = text(relation)?;
    let (id, deleted): (i64, bool) = act
        .tx
        .prepare_cached(
            "INSERT INTO links(from_id, to_id, relation) VALUES(?1, ?2, ?3)
             ON CONFLICT(from_id, to_id, relation) DO UPDATE SET deleted = deleted RETURNING id, deleted",
        )
        .and_then(|mut s| s.query_row(params![from, to, relation], |r| Ok((r.get(0)?, r.get(1)?))))
        .map_err(db)?;
    if deleted && by_user {
        act.mark(Mark::LinkDeleted, id, false)?;
    }
    Ok(id)
}

/// Shares are stored as a property of a link claim.
fn held(share: Option<Share>) -> Option<Property> {
    share.map(|s| Property {
        name: SHARE.to_owned(),
        value: s.to_string(),
    })
}

#[derive(Default)]
struct Saver {
    out: Saved,
    entities: HashSet<i64>,
    links: HashSet<i64>,
    hidden: HashSet<i64>,
}

impl Saver {
    fn claim(
        &mut self,
        act: &mut Act<'_>,
        on: (Option<i64>, Option<i64>),
        property: Option<&Property>,
        f: &Finding,
        o: Origin,
    ) -> Result<()> {
        let maker = match (f.derived, o.run) {
            (true, _) => "derived",
            (false, Some(_)) => "source",
            (false, None) => "user",
        };
        let row = claim(
            on.0,
            on.1,
            property.map(|p| (p.name.as_str(), p.value.as_str())),
            maker,
            o.run,
            confidence_number(f.confidence),
            period(f.period)?,
            o.fetched,
            o.reply,
            on.0.is_some() && property.is_some() && f.verdict,
        );
        let new = if o.run.is_some() {
            insert_untracked(&act.tx, &row)?
        } else {
            act.insert(Table::Claims, row)?.is_some()
        };
        self.out.new_claims += u32::from(new);
        Ok(())
    }

    fn finding(&mut self, act: &mut Act<'_>, f: &Finding, o: Origin) -> Result<()> {
        let by_user = o.by_user;
        match &f.found {
            Found::Entity(e) => {
                let id = entity_record(act, e, by_user, self)?;
                self.claim(act, (Some(id), None), None, f, o)
            }
            Found::Property(e, p) => {
                let id = entity_record(act, e, by_user, self)?;
                self.claim(act, (Some(id), None), Some(p), f, o)
            }
            Found::Link {
                from,
                to,
                relation,
                share,
            } => {
                // A link claim implies both ends. The period only applies to the link.
                let ends = Finding {
                    period: Period::default(),
                    ..f.clone()
                };
                let a = entity_record(act, from, by_user, self)?;
                self.claim(act, (Some(a), None), None, &ends, o)?;
                let b = entity_record(act, to, by_user, self)?;
                self.claim(act, (Some(b), None), None, &ends, o)?;
                let id = link_record(act, a, b, relation, by_user)?;
                if self.links.insert(id) {
                    self.out.links.push(LinkId(id));
                }
                let held = held(*share);
                self.claim(act, (None, Some(id)), held.as_ref(), f, o)
            }
        }
    }
}

pub(crate) fn save_reply(c: &Connection, body: &[u8]) -> Result<i64> {
    let failed = |e| CaseError::Storage(Box::new(e));
    if body.len() as u64 > MAX_REPLY {
        return Err(CaseError::NotAllowed);
    }
    let hash = Sha256::digest(body);
    let known = c
        .query_row("SELECT id FROM replies WHERE hash = ?1", [hash.as_slice()], |r| {
            r.get(0)
        })
        .optional();
    if let Some(id) = known.map_err(db)? {
        return Ok(id);
    }
    let mut z = ZlibEncoder::new(Vec::new(), Compression::default());
    z.write_all(body).map_err(failed)?;
    let packed = z.finish().map_err(failed)?;
    let size = i64::try_from(body.len()).map_err(|_| CaseError::NotAllowed)?;
    c.execute(
        "INSERT INTO replies(hash, size, body) VALUES(?1, ?2, ?3)",
        params![hash.as_slice(), size, packed],
    )
    .map_err(db)?;
    Ok(c.last_insert_rowid())
}

pub(crate) fn unpack(packed: &[u8], hash: &[u8]) -> Result<Vec<u8>> {
    let mut body = Vec::new();
    ZlibDecoder::new(packed)
        .take(MAX_REPLY)
        .read_to_end(&mut body)
        .map_err(|_| CaseError::Damaged)?;
    if Sha256::digest(&body).as_slice() == hash {
        Ok(body)
    } else {
        Err(CaseError::Damaged)
    }
}

pub(crate) fn write_report(c: &Connection, report: Report) -> Result<()> {
    let text = serde_json::to_string(&report.check()?).map_err(|e| CaseError::Storage(Box::new(e)))?;
    c.execute("REPLACE INTO meta VALUES(?1, ?2)", params![read::REPORT, text])
        .map_err(db)?;
    Ok(())
}

pub(crate) fn write_details(c: &Connection, details: &CaseDetails) -> Result<()> {
    let written = |s: &str| {
        let s = s.trim();
        if s.len() > MAX_DETAIL {
            return Err(CaseError::NotAllowed);
        }
        Ok((!s.is_empty()).then(|| s.to_owned()))
    };
    if details.review.is_some_and(|day| !(0..=LAST_DAY).contains(&day)) {
        return Err(CaseError::NotAllowed);
    }
    let values: [Value; 3] = [
        written(&details.purpose)?.into(),
        written(&details.out_of_scope)?.into(),
        details.review.into(),
    ];
    for (name, value) in read::DETAILS.iter().zip(values) {
        c.execute("REPLACE INTO meta VALUES(?1, ?2)", params![name, value])
            .map_err(db)?;
    }
    Ok(())
}

/// Adds a note unless the entity already has the same one, e.g. when a file is read twice.
fn note_once(act: &mut Act<'_>, on: i64, note: &str) -> Result<()> {
    let sql = "SELECT EXISTS(SELECT 1 FROM notes WHERE entity = ?1 AND text = ?2)";
    let known: bool = act
        .tx
        .prepare_cached(sql)
        .and_then(|mut s| s.query_row(params![on, note], |r| r.get(0)))
        .map_err(db)?;
    if !known {
        act.insert(Table::Notes, vec![on.into(), note.into(), act.now.into()])?;
    }
    Ok(())
}

fn put(act: &mut Act<'_>, graph: GraphId, positions: &[Position]) -> Result<bool> {
    let mut new = false;
    for p in positions {
        if !p.x.is_finite() || !p.y.is_finite() {
            return Err(CaseError::NotAllowed);
        }
        let sql = "SELECT (SELECT id FROM graph_items WHERE graph = ?2 AND entity = e.id) FROM entities e WHERE e.id = ?1";
        let old: Option<i64> = act
            .tx
            .prepare_cached(sql)
            .and_then(|mut s| s.query_row([p.entity.0, graph.0], |r| r.get(0)))
            .map_err(db)?;
        match old {
            Some(old) => act.delete(Table::GraphItems, old)?,
            None => new = true,
        }
        let row = vec![
            graph.0.into(),
            p.entity.0.into(),
            p.x.into(),
            p.y.into(),
            i64::from(p.pinned).into(),
        ];
        act.insert(Table::GraphItems, row)?;
    }
    Ok(new)
}

/// Name of a graph other than the main one.
fn other_graph(act: &Act<'_>, graph: GraphId) -> Result<String> {
    if graph == GraphId::MAIN {
        return Err(CaseError::NotAllowed);
    }
    read::graph(&act.tx, graph)
}

impl Case for SqliteCase {
    fn is_read_only(&self) -> bool {
        self.writer.is_none()
    }

    fn runs(&self, before: Option<RunId>, limit: u32, only: Option<Outcome>) -> Result<Vec<RunRow>> {
        self.read(|c| read::runs(c, before, limit, only))
    }

    fn is_protected(&self) -> bool {
        self.protected
    }

    fn describe(&self, details: &CaseDetails) -> Result<()> {
        let mut c = locked(self.writer.as_ref().ok_or(CaseError::ReadOnly)?);
        let act = Act::begin(&mut c, self.clock.now())?;
        write_details(&act.tx, details)?;
        act.commit()
    }

    fn report(&self) -> Result<Report> {
        self.read(|c| Ok(read::report(c)?.unwrap_or_default()))
    }

    fn save_report(&self, report: Report) -> Result<()> {
        let mut c = locked(self.writer.as_ref().ok_or(CaseError::ReadOnly)?);
        let act = Act::begin(&mut c, self.clock.now())?;
        write_report(&act.tx, report)?;
        act.commit()
    }

    fn export(&self, options: ExportOptions) -> Result<CaseData> {
        self.read(|c| exchange::dump(c, options, Numbers::New))
    }

    fn contents(&self, notes: bool) -> Result<CaseData> {
        let options = ExportOptions {
            notes,
            replies: false,
            captures: false,
        };
        self.read(|c| exchange::dump(c, options, Numbers::Own))
    }

    fn info(&self) -> Result<CaseInfo> {
        self.read(|c| read::info(c, &self.name, self.writer.is_none(), self.protected))
    }

    fn entities(&self, after: Option<EntityId>, limit: u32) -> Result<Vec<EntityRow>> {
        self.read(|c| read::entities(c, after, limit))
    }

    fn dismissals(&self) -> Result<Vec<Dismissal>> {
        self.read(read::dismissals)
    }

    fn apart(&self) -> Result<Vec<Apart>> {
        self.read(read::apart)
    }

    fn merged(&self) -> Result<Vec<Merged>> {
        self.read(read::merged)
    }

    fn links(&self, after: Option<LinkId>, limit: u32) -> Result<Vec<LinkRow>> {
        self.read(|c| read::links(c, after, limit))
    }

    fn entity(&self, id: EntityId) -> Result<EntityDetails> {
        self.read(|c| read::details(c, id))
    }

    fn parts(&self, id: EntityId) -> Result<Vec<(EntityId, Entity)>> {
        self.read(|c| read::parts(c, id))
    }

    fn link_claims(&self, id: LinkId) -> Result<Vec<ClaimRow>> {
        self.read(|c| read::link_claims(c, id))
    }

    fn claims_of_links(&self, ids: &[LinkId]) -> Result<Vec<(LinkId, ClaimRow)>> {
        self.read(|c| read::claims_of_links(c, ids))
    }

    fn dated(&self, after: Option<ClaimId>, limit: u32) -> Result<Vec<Dated>> {
        self.read(|c| read::dated(c, after, limit))
    }

    fn stated(&self, properties: &[&str]) -> Result<Vec<Stated>> {
        self.read(|c| read::stated(c, properties))
    }

    fn labels(&self, by: LabelBy) -> Result<Vec<Label>> {
        self.read(|c| read::labels(c, by))
    }

    fn search(&self, text: &str, limit: u32) -> Result<Vec<EntityRow>> {
        self.read(|c| read::search(c, text, limit))
    }

    fn claim_row(&self, claim: ClaimId) -> Result<ClaimRow> {
        self.read(|c| read::claim(c, claim))
    }

    fn reply(&self, claim: ClaimId) -> Result<Vec<u8>> {
        let (packed, hash): (Vec<u8>, Vec<u8>) = self.read(|c| {
            let sql = "SELECT p.body, p.hash FROM claims c JOIN replies p ON p.id = c.reply WHERE c.id = ?1";
            c.query_row(sql, [claim.0], |r| Ok((r.get(0)?, r.get(1)?)))
                .map_err(db)
        })?;
        unpack(&packed, &hash)
    }

    fn graphs(&self) -> Result<Vec<GraphRow>> {
        self.read(read::graphs)
    }

    fn positions(&self, graph: GraphId) -> Result<Vec<Position>> {
        self.read(|c| read::positions(c, graph))
    }

    fn rows(&self, entities: &[EntityId]) -> Result<Vec<EntityRow>> {
        self.read(|c| read::rows(c, entities))
    }

    fn looks(&self, entity: EntityId) -> Result<Vec<RunRow>> {
        self.read(|c| read::looks(c, entity))
    }

    fn run(&self, run: RunId) -> Result<(RunRow, Vec<RunClaim>)> {
        self.read(|c| read::run(c, run))
    }

    fn run_entities(&self, run: RunId) -> Result<Vec<EntityId>> {
        self.read(|c| read::run_entities(c, run))
    }

    fn add(&self, findings: &[Finding]) -> Result<Saved> {
        self.act(ChangeKind::Add, |act| {
            let mut saver = Saver::default();
            let origin = Origin {
                run: None,
                fetched: act.now,
                reply: None,
                by_user: true,
            };
            findings.iter().try_for_each(|f| saver.finding(act, f, origin))?;
            Ok(saver.out)
        })
    }

    fn add_entries(&self, entries: &[Entry]) -> Result<Saved> {
        self.act(ChangeKind::Add, |act| {
            let mut saver = Saver::default();
            let origin = Origin {
                run: None,
                fetched: act.now,
                reply: None,
                by_user: true,
            };
            for entry in entries {
                entry
                    .findings
                    .iter()
                    .try_for_each(|f| saver.finding(act, f, origin))?;
                let tag = |act: &mut Act<'_>, on: i64, tag: &str| {
                    act.insert(Table::Tags, vec![on.into(), text(tag)?.into()])
                        .map(drop)
                };
                if let Some(Found::Entity(first)) = entry.findings.first().map(|f| &f.found) {
                    let id = entity_record(act, first, true, &mut saver)?;
                    for t in &entry.tags {
                        tag(act, id, t)?;
                    }
                    if let Some(note) = &entry.note {
                        note_once(act, id, note)?;
                    }
                }
                if let Some(common) = &entry.common_tag {
                    for f in &entry.findings {
                        let (one, two) = match &f.found {
                            Found::Entity(e) | Found::Property(e, _) => (e, None),
                            Found::Link { from, to, .. } => (from, Some(to)),
                        };
                        for e in [Some(one), two].into_iter().flatten() {
                            let id = entity_record(act, e, true, &mut saver)?;
                            tag(act, id, common)?;
                        }
                    }
                }
            }
            Ok(saver.out)
        })
    }

    fn add_link(
        &self,
        from: EntityId,
        to: EntityId,
        relation: &str,
        share: Option<Share>,
        c: Confidence,
        p: Period,
    ) -> Result<LinkId> {
        self.act(ChangeKind::Add, |act| {
            for end in [from, to] {
                read::visible(&act.tx, end)?;
                act.hold(end)?;
            }
            let id = link_record(act, from.0, to.0, relation, true)?;
            let (now, c) = (act.now, confidence_number(c));
            let held = held(share);
            act.insert(
                Table::Claims,
                claim(
                    None,
                    Some(id),
                    held.as_ref().map(|p| (&*p.name, &*p.value)),
                    "user",
                    None,
                    c,
                    period(p)?,
                    now,
                    None,
                    false,
                ),
            )?;
            Ok(LinkId(id))
        })
    }

    fn add_property(&self, of: EntityId, property: &Property, c: Confidence, p: Period) -> Result<()> {
        self.act(ChangeKind::Add, |act| {
            read::visible(&act.tx, of)?;
            let (name, value) = (text(&property.name)?, text(&property.value)?);
            let (now, c) = (act.now, confidence_number(c));
            let row = claim(
                Some(of.0),
                None,
                Some((&name, &value)),
                "user",
                None,
                c,
                period(p)?,
                now,
                None,
                false,
            );
            act.insert(Table::Claims, row)?;
            act.touched.insert(of.0);
            Ok(())
        })
    }

    fn delete_entities(&self, ids: &[EntityId]) -> Result<()> {
        self.act(ChangeKind::Delete, |act| {
            let mut all = BTreeSet::new();
            for id in ids {
                let root = read::visible(&act.tx, *id)?.id;
                all.extend(read::members(&act.tx, root)?);
            }
            all.into_iter()
                .try_for_each(|m| act.mark(Mark::EntityDeleted, m, true))
        })
    }

    fn delete_link(&self, id: LinkId) -> Result<()> {
        self.act(ChangeKind::Delete, |act| {
            read::link_claims(&act.tx, id)?;
            act.mark(Mark::LinkDeleted, id.0, true)
        })
    }

    fn delete_claim(&self, id: ClaimId) -> Result<()> {
        self.act(ChangeKind::Delete, |act| {
            let sql = "SELECT maker = 'user' AND confidence > 0, entity FROM claims WHERE id = ?1";
            let (own, entity): (bool, Option<i64>) = act
                .tx
                .query_row(sql, [id.0], |r| Ok((r.get(0)?, r.get(1)?)))
                .map_err(db)?;
            if !own {
                return Err(CaseError::NotAllowed);
            }
            act.touched.extend(entity);
            act.delete(Table::Claims, id.0)
        })
    }

    fn merge(&self, keep: EntityId, other: EntityId, reason: &str) -> Result<MergeId> {
        self.act(ChangeKind::Merge, |act| {
            let (a, b) = (read::visible(&act.tx, keep)?, read::visible(&act.tx, other)?);
            if a.id == b.id || a.kind != b.kind {
                return Err(CaseError::NotAllowed);
            }
            let row = vec![a.id.0.into(), b.id.0.into(), tidy(reason).into(), act.now.into()];
            act.insert(Table::Merges, row)?
                .map(MergeId)
                .ok_or(CaseError::NotAllowed)
        })
    }

    fn unmerge(&self, id: MergeId) -> Result<()> {
        self.act(ChangeKind::Unmerge, |act| act.delete(Table::Merges, id.0))
    }

    fn add_note(&self, entity: EntityId, text: &str) -> Result<NoteId> {
        if text.trim().is_empty() || text.len() > 1 << 20 {
            return Err(CaseError::NotAllowed);
        }
        self.act(ChangeKind::Note, |act| {
            read::visible(&act.tx, entity)?;
            act.hold(entity)?;
            act.touched.insert(entity.0);
            let row = vec![entity.0.into(), text.into(), act.now.into()];
            act.insert(Table::Notes, row)?
                .map(NoteId)
                .ok_or(CaseError::NotAllowed)
        })
    }

    fn add_capture(&self, entity: EntityId, kept: &CaptureKept) -> Result<CaptureId> {
        self.act(ChangeKind::Capture, |act| {
            read::visible(&act.tx, entity)?;
            act.hold(entity)?;
            capture_record(act, entity, None, kept)
        })
    }

    fn captures(&self) -> Result<Vec<CaptureRow>> {
        self.read(read::captures)
    }

    fn reply_hashes(&self, claims: &[ClaimId]) -> Result<Vec<(ClaimId, String)>> {
        self.read(|c| read::reply_hashes(c, claims))
    }

    fn capture(&self, id: CaptureId) -> Result<CaptureContent> {
        self.read(|c| read::capture(c, id))
    }

    fn delete_capture(&self, id: CaptureId) -> Result<()> {
        self.act(ChangeKind::Delete, |act| {
            let sql = "SELECT entity FROM captures WHERE id = ?1";
            let entity: i64 = act.tx.query_row(sql, [id.0], |r| r.get(0)).map_err(db)?;
            act.touched.insert(entity);
            act.delete(Table::Captures, id.0)
        })
    }

    fn delete_note(&self, id: NoteId) -> Result<()> {
        self.act(ChangeKind::Delete, |act| {
            let entity: i64 = act
                .tx
                .query_row("SELECT entity FROM notes WHERE id = ?1", [id.0], |r| r.get(0))
                .map_err(db)?;
            act.touched.insert(entity);
            act.delete(Table::Notes, id.0)
        })
    }

    fn set_tag(&self, entities: &[EntityId], tag: &str, on: bool) -> Result<()> {
        let tag = text(tag)?;
        self.act(ChangeKind::Tag, |act| {
            for &entity in entities {
                let root = read::visible(&act.tx, entity)?.id;
                if on {
                    act.hold(entity)?;
                    act.insert(Table::Tags, vec![entity.0.into(), tag.as_str().into()])?;
                    act.touched.insert(entity.0);
                    continue;
                }
                // The tag may belong to any entity of the merge group.
                for m in read::members(&act.tx, root)? {
                    let sql = "SELECT id FROM tags WHERE entity = ?1 AND tag = ?2";
                    let id = act
                        .tx
                        .query_row(sql, params![m, tag], |r| r.get(0))
                        .optional()
                        .map_err(db)?;
                    if let Some(id) = id {
                        act.delete(Table::Tags, id)?;
                        act.touched.insert(m);
                    }
                }
            }
            Ok(())
        })
    }

    fn dismiss(&self, rule: &str, about: EntityId, reason: &str, count: u32) -> Result<()> {
        let (rule, reason) = (text(rule)?, text(reason)?);
        self.act(ChangeKind::Dismiss, |act| {
            let root = read::visible(&act.tx, about)?.id;
            forget_dismissal(act, &rule, root)?;
            act.insert(
                Table::Dismissals,
                vec![
                    root.0.into(),
                    rule.into(),
                    reason.into(),
                    count.into(),
                    act.now.into(),
                ],
            )?;
            Ok(())
        })
    }

    fn undismiss(&self, rule: &str, about: EntityId) -> Result<()> {
        self.act(ChangeKind::Dismiss, |act| {
            let root = read::visible(&act.tx, about)?.id;
            if forget_dismissal(act, rule, root)? {
                Ok(())
            } else {
                Err(CaseError::NotFound)
            }
        })
    }

    fn set_apart(&self, one: EntityId, other: EntityId, reason: &str) -> Result<()> {
        let reason = tidy(reason);
        if reason.len() > 4096 {
            return Err(CaseError::NotAllowed);
        }
        self.act(ChangeKind::Dismiss, |act| {
            let (a, b) = (read::visible(&act.tx, one)?, read::visible(&act.tx, other)?);
            if a.id == b.id || a.kind != b.kind {
                return Err(CaseError::NotAllowed);
            }
            forget_apart(act, a.id, b.id)?;
            let (x, y) = (a.id.min(b.id), a.id.max(b.id));
            let row = vec![x.0.into(), y.0.into(), reason.into(), act.now.into()];
            act.insert(Table::Apart, row)?;
            Ok(())
        })
    }

    fn unset_apart(&self, one: EntityId, other: EntityId) -> Result<()> {
        self.act(ChangeKind::Dismiss, |act| {
            let (a, b) = (read::visible(&act.tx, one)?, read::visible(&act.tx, other)?);
            if a.id != b.id && forget_apart(act, a.id, b.id)? {
                Ok(())
            } else {
                Err(CaseError::NotFound)
            }
        })
    }

    fn add_graph(&self, name: &str, positions: &[Position]) -> Result<GraphId> {
        let name = text(name)?;
        self.act(ChangeKind::Graph, |act| {
            let id = act.insert(Table::Graphs, vec![name.into()])?;
            let id = id.map(GraphId).ok_or(CaseError::NotAllowed)?;
            put(act, id, positions)?;
            Ok(id)
        })
    }

    fn rename_graph(&self, graph: GraphId, name: &str) -> Result<()> {
        let name = text(name)?;
        self.act(ChangeKind::Graph, |act| {
            let old = other_graph(act, graph)?;
            act.rename(graph.0, old, name)
        })
    }

    fn delete_graph(&self, graph: GraphId) -> Result<()> {
        self.act(ChangeKind::Graph, |act| {
            other_graph(act, graph)?;
            let items: Vec<i64> = act
                .tx
                .prepare_cached("SELECT id FROM graph_items WHERE graph = ?1")
                .and_then(|mut s| s.query_map([graph.0], |r| r.get(0))?.collect())
                .map_err(db)?;
            items
                .into_iter()
                .try_for_each(|id| act.delete(Table::GraphItems, id))?;
            act.delete(Table::Graphs, graph.0)
        })
    }

    fn take_out(&self, graph: GraphId, entities: &[EntityId]) -> Result<()> {
        self.act(ChangeKind::Graph, |act| {
            other_graph(act, graph)?;
            for id in entities {
                // Merged entities have positions of their own.
                let root = read::visible(&act.tx, *id)?.id;
                for m in read::members(&act.tx, root)? {
                    let sql = "SELECT id FROM graph_items WHERE graph = ?1 AND entity = ?2";
                    let item: Option<i64> = act
                        .tx
                        .query_row(sql, [graph.0, m], |r| r.get(0))
                        .optional()
                        .map_err(db)?;
                    if let Some(item) = item {
                        act.delete(Table::GraphItems, item)?;
                    }
                }
            }
            Ok(())
        })
    }

    fn place(&self, graph: GraphId, positions: &[Position]) -> Result<()> {
        let mut c = locked(self.writer.as_ref().ok_or(CaseError::ReadOnly)?);
        let mut act = Act::begin(&mut c, self.clock.now())?;
        read::graph(&act.tx, graph)?;
        let new = put(&mut act, graph, positions)?;
        // In the main graph everything is present, so this is always a move.
        act.finish(if new && graph != GraphId::MAIN {
            ChangeKind::Graph
        } else {
            ChangeKind::Move
        })
    }

    fn settle(&self, graph: GraphId, positions: &[Position]) -> Result<()> {
        let mut c = locked(self.writer.as_ref().ok_or(CaseError::ReadOnly)?);
        let act = Act::begin(&mut c, self.clock.now())?;
        read::graph(&act.tx, graph)?;
        {
            let sql = "INSERT INTO graph_items(graph, entity, x, y, pinned) SELECT ?5, id, ?2, ?3, ?4 FROM entities WHERE id = ?1
                ON CONFLICT(graph, entity) DO UPDATE SET x = excluded.x, y = excluded.y WHERE pinned = 0";
            let mut s = act.tx.prepare_cached(sql).map_err(db)?;
            for p in positions {
                if !p.x.is_finite() || !p.y.is_finite() {
                    return Err(CaseError::NotAllowed);
                }
                s.execute(params![p.entity.0, p.x, p.y, p.pinned, graph.0])
                    .map_err(db)?;
            }
        }
        act.commit()
    }

    fn undo(&self) -> Result<Option<ChangeKind>> {
        let mut c = locked(self.writer.as_ref().ok_or(CaseError::ReadOnly)?);
        Act::begin(&mut c, self.clock.now())?.travel(true)
    }

    fn redo(&self) -> Result<Option<ChangeKind>> {
        let mut c = locked(self.writer.as_ref().ok_or(CaseError::ReadOnly)?);
        Act::begin(&mut c, self.clock.now())?.travel(false)
    }

    fn start_run(&self, run: &RunStart) -> Result<RunId> {
        let mut c = locked(self.writer.as_ref().ok_or(CaseError::ReadOnly)?);
        let act = Act::begin(&mut c, self.clock.now())?;
        read::visible(&act.tx, run.input)?;
        act.tx
            .execute(
                "INSERT INTO runs(source, source_name, revision, origin, input, started, whole, asked_with)
                 VALUES(?1, ?2, ?3, ?4, ?5, ?6, 1, ?7)",
                params![
                    run.source,
                    run.source_name,
                    run.revision,
                    run.origin,
                    run.input.0,
                    act.now,
                    read::with_text(run.asked_with.as_ref())?
                ],
            )
            .map_err(db)?;
        let id = act.tx.last_insert_rowid();
        act.commit()?;
        Ok(RunId(id))
    }

    fn save(&self, run: RunId, findings: &[Finding], reply: Option<&[u8]>, fetched_at: i64) -> Result<Saved> {
        let mut c = locked(self.writer.as_ref().ok_or(CaseError::ReadOnly)?);
        let mut act = Act::begin(&mut c, self.clock.now())?;
        act.tx
            .query_row(
                "SELECT id FROM runs WHERE id = ?1 AND finished IS NULL",
                [run.0],
                |r| r.get::<_, i64>(0),
            )
            .map_err(db)?;
        let reply = reply.map(|b| save_reply(&act.tx, b)).transpose()?;
        let mut saver = Saver::default();
        let origin = Origin {
            run: Some(run.0),
            fetched: fetched_at,
            reply,
            by_user: false,
        };
        findings
            .iter()
            .try_for_each(|f| saver.finding(&mut act, f, origin))?;
        act.commit()?;
        Ok(saver.out)
    }

    fn add_page(&self, run: &RunStart, read: &PageRead) -> Result<Saved> {
        self.act(ChangeKind::Run, |act| {
            let id = finished_run(act, run, !read.findings.is_empty(), Some(&read.page))?;
            let quote = read.quote.as_ref().map(|q| save_reply(&act.tx, q.as_bytes()));
            let origin = Origin {
                run: Some(id),
                fetched: act.now,
                reply: quote.transpose()?,
                by_user: true,
            };
            let mut saver = Saver::default();
            read.findings
                .iter()
                .try_for_each(|f| saver.finding(act, f, origin))?;
            if let Some(kept) = &read.capture {
                capture_record(act, run.input, Some(id), kept)?;
            }
            // Record empty runs too, so they can be undone.
            act.already_done(Mark::RunWithdrawn, id, false);
            Ok(saver.out)
        })
    }

    fn add_file(&self, kept: &FileKept) -> Result<Saved> {
        self.act(ChangeKind::Run, |act| {
            let mut saver = Saver::default();
            let input = EntityId(entity_record(act, &kept.file, true, &mut saver)?);
            // Each file is its own source and origin.
            let run = RunStart {
                asked_with: None,
                source: format!("file:{}", kept.file.value()),
                source_name: kept.name.clone(),
                revision: 0,
                origin: None,
                input,
            };
            let id = run_record(act, &run, true, None)?;
            let origin = Origin {
                run: Some(id),
                fetched: act.now,
                reply: Some(save_reply(&act.tx, &kept.evidence)?),
                by_user: true,
            };
            kept.findings
                .iter()
                .try_for_each(|f| saver.finding(act, f, origin))?;
            act.already_done(Mark::RunWithdrawn, id, false);
            Ok(saver.out)
        })
    }

    fn add_graph_file(&self, kept: &GraphKept) -> Result<GraphSaved> {
        self.act(ChangeKind::Run, |act| {
            let mut saver = Saver::default();
            let input = EntityId(entity_record(act, &kept.file, true, &mut saver)?);
            let run = RunStart {
                asked_with: None,
                source: format!("{GRAPH_SOURCE}{}", kept.file.value()),
                source_name: kept.name.clone(),
                revision: 0,
                origin: None,
                input,
            };
            let id = run_record(act, &run, true, None)?;
            let about = Origin {
                run: Some(id),
                fetched: act.now,
                reply: Some(save_reply(&act.tx, &kept.evidence)?),
                by_user: true,
            };
            kept.about.iter().try_for_each(|f| saver.finding(act, f, about))?;
            // No reply: an imported graph is no evidence.
            let origin = Origin { reply: None, ..about };
            for entry in &kept.entries {
                entry
                    .findings
                    .iter()
                    .try_for_each(|f| saver.finding(act, f, origin))?;
                if let (Some(note), Some(Found::Entity(first))) =
                    (&entry.note, entry.findings.first().map(|f| &f.found))
                {
                    let on = entity_record(act, first, true, &mut saver)?;
                    note_once(act, on, note)?;
                }
            }
            let mut graphs = Vec::new();
            for g in &kept.graphs {
                let made = act.insert(Table::Graphs, vec![text(&g.name)?.into()])?;
                let made = made.map(GraphId).ok_or(CaseError::NotAllowed)?;
                let mut seen = BTreeSet::new();
                let mut positions = Vec::with_capacity(g.places.len());
                for (entity, x, y) in &g.places {
                    let entity = EntityId(entity_record(act, entity, true, &mut saver)?);
                    if seen.insert(entity) {
                        positions.push(Position {
                            entity,
                            x: *x,
                            y: *y,
                            pinned: false,
                        });
                    }
                }
                put(act, made, &positions)?;
                graphs.push(made);
            }
            act.already_done(Mark::RunWithdrawn, id, false);
            Ok(GraphSaved {
                saved: saver.out,
                graphs,
            })
        })
    }

    fn add_choice(&self, run: &RunStart, choice: &Choice) -> Result<Saved> {
        self.act(ChangeKind::Run, |act| {
            let id = finished_run(act, run, !choice.batches.is_empty(), None)?;
            let mut saver = Saver::default();
            for b in &choice.batches {
                let reply = b.reply.as_ref().map(|r| save_reply(&act.tx, r)).transpose()?;
                let origin = Origin {
                    run: Some(id),
                    fetched: b.fetched_at,
                    reply,
                    // Picked by the user, so restore it if it was deleted.
                    by_user: true,
                };
                b.findings
                    .iter()
                    .try_for_each(|f| saver.finding(act, f, origin))?;
            }
            act.already_done(Mark::RunWithdrawn, id, false);
            if let Some(same) = &choice.same {
                let chosen = EntityId(entity_record(act, same, true, &mut saver)?);
                let keep = read::visible(&act.tx, chosen)?;
                let other = read::visible(&act.tx, run.input)?;
                if keep.id != other.id {
                    let row = vec![
                        keep.id.0.into(),
                        other.id.0.into(),
                        tidy(&run.source_name).into(),
                        act.now.into(),
                    ];
                    act.insert(Table::Merges, row)?.ok_or(CaseError::NotAllowed)?;
                }
            }
            Ok(saver.out)
        })
    }

    fn has_results(&self, run: RunId) -> Result<bool> {
        self.read(|c| {
            let sql = "SELECT EXISTS(SELECT 1 FROM claims WHERE run = ?1)";
            c.query_row(sql, [run.0], |r| r.get(0)).map_err(db)
        })
    }

    fn finish_run(&self, run: RunId, outcome: Outcome, problem: Option<Problem>) -> Result<()> {
        let (outcome, problem) = (word(outcome)?, problem.map(word).transpose()?);
        self.act(ChangeKind::Run, |act| {
            let sql = "UPDATE runs SET finished = ?2, outcome = ?3, problem = ?4 WHERE id = ?1 AND finished IS NULL";
            if act
                .tx
                .execute(sql, params![run.0, act.now, outcome, problem])
                .map_err(db)?
                == 0
            {
                return Err(CaseError::NotFound);
            }
            let sql = "SELECT EXISTS(SELECT 1 FROM claims WHERE run = ?1)";
            if act.tx.query_row(sql, [run.0], |r| r.get(0)).map_err(db)? {
                act.already_done(Mark::RunWithdrawn, run.0, false);
            }
            Ok(())
        })
    }

    fn withdraw_run(&self, run: RunId) -> Result<()> {
        self.act(ChangeKind::WithdrawRun, |act| {
            let sql = "SELECT id FROM runs WHERE id = ?1 AND finished IS NOT NULL";
            act.tx
                .query_row(sql, [run.0], |r| r.get::<_, i64>(0))
                .map_err(db)?;
            act.touch_run(run.0)?;
            act.mark(Mark::RunWithdrawn, run.0, true)
        })
    }
}
