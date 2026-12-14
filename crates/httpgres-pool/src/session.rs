//! Heuristics for when a statement dirties session state enough to need
//! `DISCARD ALL` on recycle (temp objects, GUCs, listen channels, etc.).
//!
//! These heuristics never gate `ROLLBACK` — recycle always issues `ROLLBACK`.
//! When unsure whether session state may leak, mark dirty (full reset).

/// Returns true when `sql` may leave session state that a light `ROLLBACK`-only
/// recycle would not clear. Prepared-statement caches are dropped on full reset.
pub fn sql_may_dirty_session(sql: &str) -> bool {
    let trimmed = sql.trim_start();
    if trimmed.is_empty() {
        return false;
    }
    // Fast path: most HTTP queries are SELECT/INSERT/UPDATE/DELETE/WITH.
    let first = first_keyword(trimmed);
    match first.as_str() {
        "SELECT" | "WITH" | "VALUES" | "TABLE" | "SHOW" | "EXPLAIN" => {
            // SELECT of functions can take advisory locks, SET via SECURITY DEFINER
            // helpers, or otherwise mutate session state — treat broad calls as dirty.
            contains_session_side_effects(trimmed)
        }
        // CALL / DO / anonymous blocks can run arbitrary PL that mutates GUCs,
        // locks, temp objects, roles, etc. Always full reset.
        "CALL" | "DO" => true,
        "INSERT" | "UPDATE" | "DELETE" | "MERGE" | "TRUNCATE" | "COMMENT" | "ANALYZE"
        | "VACUUM" | "CHECKPOINT" | "CLUSTER" | "REINDEX" | "REFRESH" => {
            contains_session_side_effects(trimmed)
        }
        "SET" | "RESET" | "LISTEN" | "UNLISTEN" | "LOAD" | "DISCARD" | "PREPARE" | "DEALLOCATE"
        | "DECLARE" | "CLOSE" | "FETCH" | "MOVE" | "BEGIN" | "START" | "COMMIT" | "ROLLBACK"
        | "SAVEPOINT" | "RELEASE" => true,
        "CREATE" | "DROP" | "ALTER" => {
            let upper = trimmed.to_ascii_uppercase();
            upper.contains(" TEMP")
                || upper.contains("TEMPORARY")
                || upper.contains("UNLOGGED")
                || (first == "ALTER" && upper.contains(" SET "))
                || upper.contains("ROLE")
                || upper.contains("FUNCTION")
                || upper.contains("PROCEDURE")
                || upper.contains("LANGUAGE")
        }
        // Unknown verbs → full reset to be safe.
        _ => true,
    }
}

fn first_keyword(sql: &str) -> String {
    sql.split_whitespace()
        .next()
        .unwrap_or("")
        .trim_matches(|c: char| c == '(' || c == ';')
        .to_ascii_uppercase()
}

fn contains_session_side_effects(sql: &str) -> bool {
    let upper = sql.to_ascii_uppercase();
    upper.contains("CREATE TEMP")
        || upper.contains("CREATE TEMPORARY")
        || upper.contains("SET LOCAL")
        || upper.contains("SET SESSION")
        || upper.contains("SET ROLE")
        || upper.contains("SET SESSION AUTHORIZATION")
        || upper.contains("RESET ROLE")
        || upper.contains("LISTEN ")
        || upper.contains("UNLISTEN")
        || upper.contains("DISCARD ")
        // Session-level advisory locks survive ROLLBACK; DISCARD ALL unlocks them.
        || upper.contains("PG_ADVISORY_LOCK")
        || upper.contains("PG_ADVISORY_XACT_LOCK")
        || upper.contains("PG_TRY_ADVISORY_LOCK")
        || upper.contains("PG_TRY_ADVISORY_XACT_LOCK")
        // Common wrappers / indirect lock helpers (conservative).
        || upper.contains("PG_ADVISORY_UNLOCK")
        || upper.contains("SET_CONFIG(")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn select_is_clean() {
        assert!(!sql_may_dirty_session("SELECT 1"));
        assert!(!sql_may_dirty_session("  insert into t values (1)"));
    }

    #[test]
    fn set_and_temp_are_dirty() {
        assert!(sql_may_dirty_session("SET search_path TO public"));
        assert!(sql_may_dirty_session("CREATE TEMP TABLE t (id int)"));
        assert!(sql_may_dirty_session("LISTEN channel"));
        assert!(sql_may_dirty_session("SELECT pg_advisory_lock(1)"));
        assert!(sql_may_dirty_session("SELECT pg_try_advisory_lock(1)"));
    }

    #[test]
    fn call_do_and_role_are_dirty() {
        assert!(sql_may_dirty_session("CALL my_proc()"));
        assert!(sql_may_dirty_session("DO $$ BEGIN PERFORM 1; END $$"));
        assert!(sql_may_dirty_session("SET ROLE some_role"));
        assert!(sql_may_dirty_session(
            "SELECT set_config('search_path', 'public', false)"
        ));
    }
}
