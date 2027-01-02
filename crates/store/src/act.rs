//! Undoable user actions. Each step is stored as data in the same transaction as the change.

use crate::{Result, db};
use osint_engine::{CaseError, ChangeKind};
use osint_model::{EntityId, Period, Within};
use rusqlite::{Connection, OptionalExtension, Transaction, params, params_from_iter, types::Value as Sql};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeSet;

/// Tables that actions may write to. Undo never touches anything else.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Table {
    Claims,
    Merges,
    Notes,
    Tags,
    Graphs,
    GraphItems,
    Dismissals,
    Apart,
    Captures,
}

impl Table {
    const fn sql(self) -> (&'static str, &'static [&'static str]) {
        match self {
            Self::Claims => (
                "claims",
                &[
                    "entity",
                    "link",
                    "property",
                    "value",
                    "maker",
                    "run",
                    "confidence",
                    "valid_from",
                    "valid_to",
                    "fetched",
                    "reply",
                    "verdict",
                    "from_within",
                    "to_within",
                ],
            ),
            Self::Merges => ("merges", &["kept", "merged", "reason", "at"]),
            Self::Notes => ("notes", &["entity", "text", "at"]),
            Self::Tags => ("tags", &["entity", "tag"]),
            Self::Graphs => ("graphs", &["name"]),
            Self::GraphItems => ("graph_items", &["graph", "entity", "x", "y", "pinned"]),
            Self::Dismissals => ("dismissals", &["entity", "rule", "reason", "size", "at"]),
            Self::Apart => ("apart", &["one", "other", "reason", "at"]),
            Self::Captures => (
                "captures",
                &[
                    "entity", "run", "page", "title", "at", "way", "picture", "text", "hash",
                ],
            ),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Mark {
    EntityDeleted,
    LinkDeleted,
    RunWithdrawn,
}

impl Mark {
    const fn sql(self) -> &'static str {
        match self {
            Self::EntityDeleted => "UPDATE entities SET deleted = ?2 WHERE id = ?1 AND deleted <> ?2",
            Self::LinkDeleted => "UPDATE links SET deleted = ?2 WHERE id = ?1 AND deleted <> ?2",
            Self::RunWithdrawn => "UPDATE runs SET withdrawn = ?2 WHERE id = ?1 AND withdrawn <> ?2",
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case", deny_unknown_fields)]
enum Step {
    Insert { table: Table, id: i64, row: Vec<Value> },
    Delete { table: Table, id: i64, row: Vec<Value> },
    Mark { mark: Mark, id: i64, on: bool },
    Rename { graph: i64, from: String, to: String },
}

pub(crate) struct Act<'c> {
    pub tx: Transaction<'c>,
    pub now: i64,
    steps: Vec<Step>,
    /// Entities whose search index needs an update.
    pub touched: BTreeSet<i64>,
}

fn to_json(v: Sql) -> Result<Value> {
    Ok(match v {
        Sql::Null => Value::Null,
        Sql::Integer(i) => i.into(),
        Sql::Real(f) => f.into(),
        Sql::Text(s) => s.into(),
        Sql::Blob(_) => return Err(CaseError::Damaged),
    })
}

fn to_sql(v: &Value) -> Result<Sql> {
    Ok(match v {
        Value::Null => Sql::Null,
        Value::String(s) => Sql::Text(s.clone()),
        Value::Number(n) => match n.as_i64() {
            Some(i) => Sql::Integer(i),
            None => Sql::Real(n.as_f64().ok_or(CaseError::Damaged)?),
        },
        _ => return Err(CaseError::Damaged),
    })
}

fn insert(tx: &Connection, table: Table, id: Option<i64>, row: &[Value], or: &str) -> Result<Option<i64>> {
    let (name, columns) = table.sql();
    let mut values = vec![id.map_or(Sql::Null, Sql::Integer)];
    for v in row {
        values.push(to_sql(v)?);
    }
    // Steps from older schema versions lack the last columns: one before 3, two more before 8.
    if table == Table::Claims && [columns.len() - 3, columns.len() - 2].contains(&row.len()) {
        values.resize(columns.len() + 1, Sql::Integer(0));
    }
    if values.len() != columns.len() + 1 {
        return Err(CaseError::Damaged);
    }
    let marks = vec!["?"; values.len()].join(",");
    let sql = format!(
        "INSERT {or} INTO {name}(id,{}) VALUES({marks})",
        columns.join(",")
    );
    let n = tx
        .prepare_cached(&sql)
        .and_then(|mut s| s.execute(params_from_iter(values)))
        .map_err(db)?;
    Ok((n > 0).then(|| tx.last_insert_rowid()))
}

fn delete(tx: &Connection, table: Table, id: i64) -> Result<()> {
    let sql = format!("DELETE FROM {} WHERE id = ?1", table.sql().0);
    if tx.execute(&sql, [id]).map_err(db)? == 1 {
        Ok(())
    } else {
        Err(CaseError::NotFound)
    }
}

fn rename(tx: &Connection, graph: i64, name: &str) -> Result<()> {
    tx.execute("UPDATE graphs SET name = ?2 WHERE id = ?1", params![graph, name])
        .map_err(db)?;
    Ok(())
}

fn row(tx: &Connection, table: Table, id: i64) -> Result<Option<Vec<Value>>> {
    let (name, columns) = table.sql();
    let raw: Option<Vec<Sql>> = tx
        .query_row(
            &format!("SELECT {} FROM {name} WHERE id = ?1", columns.join(",")),
            [id],
            |r| (0..columns.len()).map(|i| r.get(i)).collect(),
        )
        .optional()
        .map_err(db)?;
    raw.map(|r| r.into_iter().map(to_json).collect()).transpose()
}

impl<'c> Act<'c> {
    pub fn begin(c: &'c mut Connection, now: i64) -> Result<Self> {
        let tx = c
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(db)?;
        Ok(Self {
            tx,
            now,
            steps: Vec::new(),
            touched: BTreeSet::new(),
        })
    }

    /// Inserts a row, `None` if an identical one exists.
    pub fn insert(&mut self, table: Table, row: Vec<Value>) -> Result<Option<i64>> {
        let id = insert(&self.tx, table, None, &row, "OR IGNORE")?;
        if let Some(id) = id {
            self.steps.push(Step::Insert { table, id, row });
        }
        Ok(id)
    }

    pub fn delete(&mut self, table: Table, id: i64) -> Result<()> {
        let row = row(&self.tx, table, id)?.ok_or(CaseError::NotFound)?;
        delete(&self.tx, table, id)?;
        self.steps.push(Step::Delete { table, id, row });
        Ok(())
    }

    pub fn rename(&mut self, graph: i64, from: String, to: String) -> Result<()> {
        if from != to {
            rename(&self.tx, graph, &to)?;
            self.steps.push(Step::Rename { graph, from, to });
        }
        Ok(())
    }

    /// Sets a flag. No-op if it has that value already.
    pub fn mark(&mut self, mark: Mark, id: i64, on: bool) -> Result<()> {
        if self
            .tx
            .prepare_cached(mark.sql())
            .and_then(|mut s| s.execute(params![id, on]))
            .map_err(db)?
            > 0
        {
            self.steps.push(Step::Mark { mark, id, on });
        }
        Ok(())
    }

    /// Records a step that is already applied (results of a finished run).
    pub fn already_done(&mut self, mark: Mark, id: i64, on: bool) {
        self.steps.push(Step::Mark { mark, id, on });
    }

    /// Commits the action and clears the redo stack.
    pub fn finish(self, kind: ChangeKind) -> Result<()> {
        if !self.steps.is_empty() {
            let steps = serde_json::to_string(&self.steps).map_err(|e| CaseError::Storage(Box::new(e)))?;
            self.tx
                .execute("DELETE FROM changes WHERE undone = 1", [])
                .map_err(db)?;
            self.tx
                .execute(
                    "INSERT INTO changes(kind, at, steps) VALUES(?1, ?2, ?3)",
                    params![word(kind)?, self.now, steps],
                )
                .map_err(db)?;
        }
        self.commit()
    }

    /// Commits without an undo record.
    pub fn commit(self) -> Result<()> {
        for id in &self.touched {
            reindex(&self.tx, *id)?;
        }
        self.tx
            .execute("REPLACE INTO meta VALUES('changed', ?1)", [self.now])
            .map_err(db)?;
        self.tx.commit().map_err(db)
    }

    pub fn travel(mut self, back: bool) -> Result<Option<ChangeKind>> {
        let sql = if back {
            "SELECT id, kind, steps FROM changes WHERE undone = 0 ORDER BY id DESC LIMIT 1"
        } else {
            "SELECT id, kind, steps FROM changes WHERE undone = 1 ORDER BY id LIMIT 1"
        };
        let next: Option<(i64, String, String)> = self
            .tx
            .query_row(sql, [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .optional()
            .map_err(db)?;
        let Some((id, kind, steps)) = next else {
            return Ok(None);
        };
        let steps: Vec<Step> = serde_json::from_str(&steps).map_err(|_| CaseError::Damaged)?;
        if back {
            steps.iter().rev().try_for_each(|s| self.replay(s, true))?;
        } else {
            steps.iter().try_for_each(|s| self.replay(s, false))?;
        }
        self.tx
            .execute("UPDATE changes SET undone = ?2 WHERE id = ?1", params![id, back])
            .map_err(db)?;
        self.commit()?;
        parse(kind).map(Some)
    }

    fn replay(&mut self, step: &Step, back: bool) -> Result<()> {
        match step {
            Step::Mark { mark, id, on } => {
                self.tx
                    .execute(mark.sql(), params![id, *on != back])
                    .map_err(db)?;
                if *mark == Mark::RunWithdrawn {
                    self.touch_run(*id)?;
                }
            }
            Step::Rename { graph, from, to } => rename(&self.tx, *graph, if back { from } else { to })?,
            Step::Insert { table, id, row } | Step::Delete { table, id, row } => {
                if matches!(step, Step::Insert { .. }) == back {
                    match table {
                        // Automatic placement isn't recorded, so entities may have appeared or vanished
                        // since.
                        Table::GraphItems => {
                            self.tx
                                .execute("DELETE FROM graph_items WHERE id = ?1", [id])
                                .map_err(db)?;
                        }
                        Table::Graphs => {
                            self.tx
                                .execute("DELETE FROM graph_items WHERE graph = ?1", [id])
                                .map_err(db)?;
                            delete(&self.tx, *table, *id)?;
                        }
                        _ => delete(&self.tx, *table, *id)?,
                    }
                } else {
                    // May have been placed automatically in the meantime.
                    let or = if *table == Table::GraphItems {
                        "OR REPLACE"
                    } else {
                        ""
                    };
                    insert(&self.tx, *table, Some(*id), row, or)?;
                }
                // Column 0 of claims, notes, tags and captures is the entity.
                if matches!(
                    table,
                    Table::Claims | Table::Notes | Table::Tags | Table::Captures
                ) {
                    self.touched.extend(row.first().and_then(Value::as_i64));
                }
            }
        }
        Ok(())
    }

    pub fn touch_run(&mut self, run: i64) -> Result<()> {
        let ids: Vec<i64> = self
            .tx
            .prepare_cached("SELECT DISTINCT entity FROM claims WHERE run = ?1 AND entity IS NOT NULL")
            .and_then(|mut s| s.query_map([run], |r| r.get(0))?.collect())
            .map_err(db)?;
        self.touched.extend(ids);
        Ok(())
    }

    /// Keeps an entity visible without claiming anything about it.
    pub fn hold(&mut self, entity: EntityId) -> Result<()> {
        let now = self.now;
        self.insert(
            Table::Claims,
            claim(
                Some(entity.0),
                None,
                None,
                "user",
                None,
                0,
                Period::default(),
                now,
                None,
                false,
            ),
        )?;
        Ok(())
    }
}

const fn within_number(w: Option<Within>) -> i64 {
    match w {
        None => 0,
        Some(Within::Month) => 1,
        Some(Within::Year) => 2,
    }
}

/// Same order as [`Table::Claims`].
#[expect(clippy::too_many_arguments, reason = "one argument per column")]
pub(crate) fn claim(
    entity: Option<i64>,
    link: Option<i64>,
    property: Option<(&str, &str)>,
    maker: &str,
    run: Option<i64>,
    confidence: i64,
    period: Period,
    fetched: i64,
    reply: Option<i64>,
    verdict: bool,
) -> Vec<Value> {
    vec![
        entity.into(),
        link.into(),
        property.map(|p| p.0).into(),
        property.map(|p| p.1).into(),
        maker.into(),
        run.into(),
        confidence.into(),
        period.from.into(),
        period.to.into(),
        fetched.into(),
        reply.into(),
        i64::from(verdict).into(),
        within_number(period.from_within).into(),
        within_number(period.to_within).into(),
    ]
}

/// Run claims need no undo record, as runs are undone as a whole.
pub(crate) fn insert_untracked(tx: &Connection, row: &[Value]) -> Result<bool> {
    Ok(insert(tx, Table::Claims, None, row, "OR IGNORE")?.is_some())
}

/// Rebuilds the search index of an entity: values, active properties, notes, tags and capture titles.
pub(crate) fn reindex(tx: &Connection, id: i64) -> Result<()> {
    let mut parts: Vec<String> = tx
        .prepare_cached(
            "SELECT display FROM entities WHERE id = ?1
             UNION SELECT value FROM entities WHERE id = ?1 AND value NOT GLOB '[?]*'
             UNION SELECT c.value FROM claims c LEFT JOIN runs r ON r.id = c.run
               WHERE c.entity = ?1 AND c.value IS NOT NULL AND ifnull(r.withdrawn, 0) = 0
             UNION SELECT text FROM notes WHERE entity = ?1
             UNION SELECT tag FROM tags WHERE entity = ?1
             UNION SELECT title FROM captures WHERE entity = ?1 AND title <> ''",
        )
        .and_then(|mut s| s.query_map([id], |r| r.get(0))?.collect())
        .map_err(db)?;
    for p in &mut parts {
        *p = osint_model::fold(p);
    }
    tx.prepare_cached("DELETE FROM search WHERE rowid = ?1")
        .and_then(|mut s| s.execute([id]))
        .map_err(db)?;
    tx.prepare_cached("INSERT INTO search(rowid, text) VALUES(?1, ?2)")
        .and_then(|mut s| s.execute(params![id, parts.join("\n")]))
        .map_err(db)?;
    Ok(())
}

/// Serialised name of an enum value.
pub(crate) fn word(name: impl Serialize) -> Result<String> {
    match serde_json::to_value(name) {
        Ok(Value::String(s)) => Ok(s),
        _ => Err(CaseError::NotAllowed),
    }
}

pub(crate) fn parse<T: serde::de::DeserializeOwned>(word: String) -> Result<T> {
    serde_json::from_value(Value::String(word)).map_err(|_| CaseError::Damaged)
}

/// Undoes and redoes the given steps in a small case.
#[cfg(fuzzing)]
pub fn fuzz_steps(steps: &str) {
    let run = || -> Result<()> {
        let mut c = crate::sound::memory()?;
        c.execute_batch(
            "INSERT INTO entities(id, type, value, display, deleted) VALUES(1, 'domain', 'a.example', 'a.example', 0);
             INSERT INTO graphs(id, name) VALUES(1, 'one');",
        )
        .map_err(db)?;
        c.execute(
            "INSERT INTO changes(kind, at, steps) VALUES('note', 0, ?1)",
            [steps],
        )
        .map_err(db)?;
        for back in [true, false, true] {
            Act::begin(&mut c, 0)?.travel(back)?;
        }
        Ok(())
    };
    let _ = run();
}
