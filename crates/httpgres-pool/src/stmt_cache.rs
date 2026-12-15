//! Bounded per-connection prepared-statement LRU.
//!
//! Hash lookup with a fast path for the most recently used statement. Evicts one entry instead of
//! clearing the whole cache. Does not cache query results.
//!
//! Also caches SQL session-dirty classification and a reusable
//! [`RowEncodePlan`] so warm executes avoid re-scanning SQL and rebuilding
//! column encoders / escaped JSON keys on every request.

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use tokio_postgres::Statement;

use crate::row::RowEncodePlan;

#[derive(Clone, Debug)]
pub struct CachedStmt {
    pub stmt: Statement,
    /// Result of [`crate::session::sql_may_dirty_session`] for this SQL.
    pub may_dirty: bool,
    /// Column encode plan + escaped keys + field metadata (stable for this prepare).
    pub plan: Arc<RowEncodePlan>,
}

impl CachedStmt {
    pub fn new(stmt: Statement, may_dirty: bool, sql: &str) -> Self {
        let plan = Arc::new(RowEncodePlan::from_columns(stmt.columns(), sql));
        Self {
            stmt,
            may_dirty,
            plan,
        }
    }

    /// Approximate retained metadata bytes (excludes the server-side statement).
    pub fn approx_plan_bytes(&self) -> usize {
        self.plan.approx_bytes()
    }
}

#[derive(Debug, Default)]
pub struct StmtLru {
    map: HashMap<String, CachedStmt>,
    /// Oldest at front, newest at back.
    order: VecDeque<String>,
    /// Sum of [`CachedStmt::approx_plan_bytes`] for entries currently in the map.
    plan_bytes: usize,
}

impl StmtLru {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        self.map.clear();
        self.order.clear();
        self.plan_bytes = 0;
    }

    #[allow(dead_code)]
    pub fn len(&self) -> usize {
        self.map.len()
    }

    #[allow(dead_code)]
    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    #[allow(dead_code)]
    pub fn plan_bytes(&self) -> usize {
        self.plan_bytes
    }

    /// Touch+get: moves key to MRU on hit.
    pub fn get(&mut self, sql: &str) -> Option<CachedStmt> {
        let entry = self.map.get(sql)?;
        if self.order.back().is_some_and(|k| k == sql) {
            return Some(entry.clone());
        }
        if let Some(pos) = self.order.iter().rposition(|k| k == sql) {
            if let Some(k) = self.order.remove(pos) {
                self.order.push_back(k);
            }
        }
        Some(entry.clone())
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
        let new_bytes = entry.approx_plan_bytes();
        if let Some(existing) = self.map.get_mut(&sql) {
            self.plan_bytes = self
                .plan_bytes
                .saturating_sub(existing.approx_plan_bytes())
                .saturating_add(new_bytes);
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
                    self.plan_bytes = self.plan_bytes.saturating_sub(old_stmt.approx_plan_bytes());
                    evicted = Some((old_key, old_stmt));
                }
            } else {
                break;
            }
        }
        self.order.push_back(sql.clone());
        self.plan_bytes = self.plan_bytes.saturating_add(new_bytes);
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
        assert_eq!(c.plan_bytes(), 0);
    }
}
