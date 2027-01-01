//! Shared storage for recipes and rules.

use crate::{DEFAULT_RECIPES, DEFAULT_RULES, Result, changed, db, new_id, yaml};
use osint_engine::LibraryError;
use osint_model::{Recipe, Rule, fold};
use rusqlite::{Connection, OptionalExtension, Row, Transaction, params};
use serde::{Serialize, de::DeserializeOwned};

pub(crate) trait Item: Serialize + DeserializeOwned + PartialEq {
    /// Table name, inserted into the statements. Always a constant.
    const TABLE: &'static str;
    /// Bundled defaults: (id, YAML).
    const DEFAULTS: &'static [(&'static str, &'static str)];
    fn name(&self) -> &str;
}

impl Item for Recipe {
    const TABLE: &'static str = "recipes";
    const DEFAULTS: &'static [(&'static str, &'static str)] = DEFAULT_RECIPES;
    fn name(&self) -> &str {
        &self.name
    }
}

impl Item for Rule {
    const TABLE: &'static str = "rules";
    const DEFAULTS: &'static [(&'static str, &'static str)] = DEFAULT_RULES;
    fn name(&self) -> &str {
        self.name.any()
    }
}

pub(crate) type Kept<T> = (String, i64, T);
/// Revision, time in Unix ms and content.
pub(crate) type Version<T> = (i64, Option<i64>, T);

fn json(item: &impl Item) -> Result<String> {
    serde_json::to_string(item).map_err(|e| LibraryError::Storage(Box::new(e)))
}

fn row(r: &Row<'_>) -> rusqlite::Result<Kept<String>> {
    Ok((r.get(0)?, r.get(1)?, r.get(2)?))
}

fn insert<T: Item>(tx: &Transaction<'_>, id: &str, item: &T, now: i64) -> Result<()> {
    let sql = format!("INSERT INTO {}(id, revision, record) VALUES(?1, 1, ?2)", T::TABLE);
    changed(tx.execute(&sql, params![id, json(item)?]))?;
    remember::<T>(tx, id, now)
}

/// Copies the current revision to the history.
fn remember<T: Item>(tx: &Transaction<'_>, id: &str, now: i64) -> Result<()> {
    let sql = format!(
        "INSERT INTO {0}_history SELECT id, revision, ?2, record FROM {0} WHERE id = ?1",
        T::TABLE
    );
    changed(tx.execute(&sql, params![id, now]))
}

/// Adds missing defaults, including deleted ones, which come back unchanged.
pub(crate) fn give<T: Item>(tx: &Transaction<'_>, now: i64) -> Result<u32> {
    let sql = format!("SELECT deleted FROM {} WHERE id = ?1", T::TABLE);
    let mut count = 0;
    for (id, text) in T::DEFAULTS {
        let deleted: Option<bool> = tx.query_row(&sql, [id], |r| r.get(0)).optional().map_err(db)?;
        match deleted {
            Some(false) => continue,
            Some(true) => delete::<T>(tx, id, false)?,
            None => insert::<T>(tx, id, &yaml::read_plain(text)?, now)?,
        }
        count += 1;
    }
    Ok(count)
}

pub(crate) fn all<T: Item>(c: &Connection, deleted: bool) -> Result<Vec<Kept<T>>> {
    let sql = format!("SELECT id, revision, record FROM {} WHERE deleted = ?1", T::TABLE);
    let mut q = c.prepare_cached(&sql).map_err(db)?;
    let mut all = Vec::new();
    for found in q.query_map([deleted], row).map_err(db)? {
        let (id, revision, text) = found.map_err(db)?;
        // Skip unreadable entries instead of failing the whole list.
        if let Ok(item) = serde_json::from_str::<T>(&text) {
            all.push((id, revision, item));
        }
    }
    all.sort_by_cached_key(|(id, _, item)| (fold(item.name()), id.clone()));
    Ok(all)
}

pub(crate) fn one<T: Item>(c: &Connection, id: &str) -> Result<Kept<T>> {
    let sql = format!(
        "SELECT id, revision, record FROM {} WHERE id = ?1 AND deleted = 0",
        T::TABLE
    );
    let (id, revision, text) = c.query_row(&sql, [id], row).map_err(db)?;
    let item = serde_json::from_str(&text).map_err(|_| LibraryError::Damaged)?;
    Ok((id, revision, item))
}

/// Newest first, including the current revision.
pub(crate) fn history<T: Item>(c: &Connection, id: &str) -> Result<Vec<Version<T>>> {
    one::<T>(c, id)?;
    let sql = format!(
        "SELECT revision, saved, record FROM {}_history WHERE id = ?1 ORDER BY revision DESC",
        T::TABLE
    );
    let mut q = c.prepare_cached(&sql).map_err(db)?;
    let rows = q
        .query_map([id], |r| Ok((r.get(0)?, r.get(1)?, r.get::<_, String>(2)?)))
        .map_err(db)?;
    let mut all = Vec::new();
    for found in rows {
        let (revision, saved, text) = found.map_err(db)?;
        if let Ok(item) = serde_json::from_str(&text) {
            all.push((revision, saved, item));
        }
    }
    Ok(all)
}

pub(crate) fn add<T: Item>(tx: &Transaction<'_>, item: &T, now: i64) -> Result<Kept<T>> {
    let id = new_id(item.name());
    insert(tx, &id, item, now)?;
    one(tx, &id)
}

/// `base` is the revision that was edited.
pub(crate) fn update<T: Item>(
    tx: &Transaction<'_>,
    id: &str,
    base: i64,
    item: &T,
    now: i64,
) -> Result<Kept<T>> {
    let sql = format!(
        "SELECT revision, record FROM {} WHERE id = ?1 AND deleted = 0",
        T::TABLE
    );
    let (revision, text): (i64, String) = tx
        .query_row(&sql, [id], |r| Ok((r.get(0)?, r.get(1)?)))
        .map_err(db)?;
    if revision != base {
        return Err(LibraryError::Changed);
    }
    // Identical revisions would only clutter the history.
    if serde_json::from_str::<T>(&text).is_ok_and(|old| old == *item) {
        return one(tx, id);
    }
    let sql = format!(
        "UPDATE {} SET revision = revision + 1, record = ?2 WHERE id = ?1",
        T::TABLE
    );
    changed(tx.execute(&sql, params![id, json(item)?]))?;
    remember::<T>(tx, id, now)?;
    one(tx, id)
}

pub(crate) fn delete<T: Item>(c: &Connection, id: &str, deleted: bool) -> Result<()> {
    let sql = format!(
        "UPDATE {} SET deleted = ?2 WHERE id = ?1 AND deleted <> ?2",
        T::TABLE
    );
    changed(c.execute(&sql, params![id, deleted]))
}

/// Deletes an item and its history for good. Only from the trash.
pub(crate) fn purge<T: Item>(tx: &Transaction<'_>, id: &str) -> Result<()> {
    let sql = format!("SELECT deleted FROM {} WHERE id = ?1", T::TABLE);
    if !tx.query_row(&sql, [id], |r| r.get::<_, bool>(0)).map_err(db)? {
        return Err(LibraryError::NotAllowed);
    }
    changed(tx.execute(&format!("DELETE FROM {} WHERE id = ?1", T::TABLE), [id]))
}
