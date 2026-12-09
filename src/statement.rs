//! Classifies SQL text so drivers can refuse statements that modify data or
//! schema unless the request carries the user's confirmation.

/// Whether a statement only reads, as far as its leading keyword tells.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatementKind {
    /// `SELECT`, `WITH`, `EXPLAIN`, `SHOW`, `DESCRIBE`, `VALUES`.
    Read,
    /// Anything else (DML, DDL, PL/SQL blocks, unknown keywords).
    Mutation,
}

const READ_KEYWORDS: &[&str] = &[
    "SELECT", "WITH", "EXPLAIN", "SHOW", "DESCRIBE", "DESC", "VALUES",
];

/// Classifies `sql` by its first keyword, skipping whitespace, comments and
/// opening parentheses. Unknown or empty input counts as a mutation, so the
/// safe default is to ask.
pub fn classify(sql: &str) -> StatementKind {
    let keyword = first_keyword(sql).to_ascii_uppercase();
    if READ_KEYWORDS.contains(&keyword.as_str()) {
        StatementKind::Read
    } else {
        StatementKind::Mutation
    }
}

fn first_keyword(sql: &str) -> &str {
    let mut rest = sql;
    loop {
        rest = rest.trim_start_matches(|c: char| c.is_whitespace() || c == '(');
        if let Some(after) = rest.strip_prefix("--") {
            rest = after.split_once('\n').map_or("", |(_, tail)| tail);
        } else if let Some(after) = rest.strip_prefix("/*") {
            rest = after.split_once("*/").map_or("", |(_, tail)| tail);
        } else {
            break;
        }
    }
    let end = rest
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .unwrap_or(rest.len());
    &rest[..end]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads() {
        for sql in [
            "select 1 from dual",
            "  -- comment\n SELECT * FROM t",
            "/* a */ /* b */with x as (select 1 from dual) select * from x",
            "(select 1 from dual)",
            "explain plan for select 1 from dual",
        ] {
            assert_eq!(classify(sql), StatementKind::Read, "{sql}");
        }
    }

    #[test]
    fn mutations_and_unknowns() {
        for sql in [
            "insert into t values (1)",
            "UPDATE t SET a = 1",
            "delete from t",
            "drop table t",
            "alter table t add c int",
            "truncate table t",
            "begin null; end;",
            "merge into t using s on (1=1) when matched then update set a = 1",
            "",
            "-- only a comment",
            "selectx 1",
        ] {
            assert_eq!(classify(sql), StatementKind::Mutation, "{sql}");
        }
    }
}
