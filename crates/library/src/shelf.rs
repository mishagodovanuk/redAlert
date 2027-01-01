//! Shared storage for recipes and rules.

use crate::{DEFAULT_RECIPES, DEFAULT_RULES, Result, changed, db, new_id, yaml};
use osint_engine::LibraryError;
use osint_model::{Recipe, Rule, fold};
use rusqlite::{Connection, Row, Transaction, params};
use serde::{Serialize, de::DeserializeOwned};

pub(crate) trait Item: Serialize + DeserializeOwned {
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

fn json(item: &impl Item) -> Result<String> {
    serde_json::to_string(item).map_err(|e| LibraryError::Storage(Box::new(e)))
}

fn row(r: &Row<'_>) -> rusqlite::Result<Kept<String>> {
    Ok((r.get(0)?, r.get(1)?, r.get(2)?))
}

/// Adds missing defaults, including deleted ones, which come back unchanged.
pub(crate) fn give<T: Item>(tx: &Transaction<'_>) -> Result<u32> {
    let sql = format!(
        "INSERT INTO {}(id, revision, record) VALUES(?1, 1, ?2)
         ON CONFLICT(id) DO UPDATE SET deleted = 0 WHERE deleted = 1",
        T::TABLE
    );
    let mut count = 0;
    for (id, text) in T::DEFAULTS {
        let item: T = yaml::read_plain(text)?;
        count += tx.execute(&sql, params![id, json(&item)?]).map_err(db)?;
    }
    Ok(u32::try_from(count).unwrap_or(u32::MAX))
}

pub(crate) fn all<T: Item>(c: &Connection) -> Result<Vec<Kept<T>>> {
    let sql = format!("SELECT id, revision, record FROM {} WHERE deleted = 0", T::TABLE);
    let mut q = c.prepare_cached(&sql).map_err(db)?;
    let mut all = Vec::new();
    for found in q.query_map([], row).map_err(db)? {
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

pub(crate) fn add<T: Item>(c: &Connection, item: &T) -> Result<Kept<T>> {
    let id = new_id(item.name());
    let sql = format!("INSERT INTO {}(id, revision, record) VALUES(?1, 1, ?2)", T::TABLE);
    changed(c.execute(&sql, params![id, json(item)?]))?;
    one(c, &id)
}

/// `base` is the revision that was edited.
pub(crate) fn update<T: Item>(tx: &Transaction<'_>, id: &str, base: i64, item: &T) -> Result<Kept<T>> {
    let sql = format!("SELECT revision FROM {} WHERE id = ?1 AND deleted = 0", T::TABLE);
    let now: i64 = tx.query_row(&sql, [id], |r| r.get(0)).map_err(db)?;
    if now != base {
        return Err(LibraryError::Changed);
    }
    let sql = format!(
        "UPDATE {} SET revision = revision + 1, record = ?2 WHERE id = ?1",
        T::TABLE
    );
    changed(tx.execute(&sql, params![id, json(item)?]))?;
    one(tx, id)
}

pub(crate) fn delete<T: Item>(c: &Connection, id: &str, deleted: bool) -> Result<()> {
    let sql = format!(
        "UPDATE {} SET deleted = ?2 WHERE id = ?1 AND deleted <> ?2",
        T::TABLE
    );
    changed(c.execute(&sql, params![id, deleted]))
}
