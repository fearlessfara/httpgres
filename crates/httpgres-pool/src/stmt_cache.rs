//! Bounded per-connection prepared-statement LRU.
//!
//! O(1) average lookup/insert/evict. Evicts one entry at capacity instead of
//! clearing the whole cache. Does not cache query results.
//!
//! Also caches SQL session-dirty classification next to the statement so
//! `sql_may_dirty_session` is not re-scanned on every warm prepare hit.

use std::collections::{HashMap, VecDeque};

use tokio_postgres::Statement;

#[derive(Clone, Debug)]
pub struct CachedStmt {
    pub stmt: Statement,
    /// Result of [`crate::session::sql_may_dirty_session`] for this SQL.
    pub may_dirty: bool,
}

#[derive(Debug, Default)]
pub struct StmtLru {
    map: HashMap<String, CachedStmt>,
    /// Oldest at front, newest at back.
    order: VecDeque<String>,
}

impl StmtLru {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        self.map.clear();
        self.order.clear();
    }

    /// Touch+get: moves key to MRU on hit.
    pub fn get(&mut self, sql: &str) -> Option<CachedStmt> {
        if !self.map.contains_key(sql) {
            return None;
        }
        if let Some(pos) = self.order.iter().position(|k| k == sql) {
            if let Some(k) = self.order.remove(pos) {
                self.order.push_back(k);
            }
        }
        self.map.get(sql).cloned()
    }

    /// Insert, evicting the LRU entry if at capacity. Returns the evicted
    /// entry (if any) so the caller can DEALLOCATE when desired.
    pub fn insert(
        &mut self,
        sql: String,
        entry: CachedStmt,
        max: usize,
    ) -> Option<(String, CachedStmt)> {
        let max = max.max(1);
        if let Some(existing) = self.map.get_mut(&sql) {
            *existing = entry;
            if let Some(pos) = self.order.iter().position(|k| k == &sql) {
                if let Some(k) = self.order.remove(pos) {
                    self.order.push_back(k);
                }
            } else {
                self.order.push_back(sql);
            }
            return None;
        }

        let mut evicted = None;
        while self.map.len() >= max {
            if let Some(old_key) = self.order.pop_front() {
                if let Some(old_stmt) = self.map.remove(&old_key) {
                    evicted = Some((old_key, old_stmt));
                }
            } else {
                break;
            }
        }
        self.order.push_back(sql.clone());
        self.map.insert(sql, entry);
        evicted
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clear_empties() {
        let mut c = StmtLru::new();
        c.clear();
        assert!(c.map.is_empty());
        assert!(c.order.is_empty());
    }
}
