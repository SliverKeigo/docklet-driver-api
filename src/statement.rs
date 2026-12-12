//! Classifies SQL text so drivers refuse mutating statements without confirmation.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatementKind { Read, Mutation }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tok<'a> { Word(&'a str), Semi, LParen, Other, ExecComment }

struct Scanner<'a> { src: &'a str, i: usize }

impl<'a> Scanner<'a> {
    fn new(sql: &'a str) -> Self { Self { src: sql.strip_prefix('\u{FEFF}').unwrap_or(sql), i: 0 } }

    fn next_tok(&mut self) -> Option<Tok<'a>> {
        let (b, len) = (self.src.as_bytes(), self.src.len());
        loop {
            while self.i < len && b[self.i].is_ascii_whitespace() { self.i += 1; }
            if self.i >= len { return None; }
            if (b[self.i] == b'-' && self.i + 1 < len && b[self.i + 1] == b'-') || b[self.i] == b'#' {
                self.i += 1;
                while self.i < len && b[self.i] != b'\n' { self.i += 1; }
            } else if b[self.i] == b'/' && self.i + 1 < len && b[self.i + 1] == b'*' {
                if self.i + 2 < len && b[self.i + 2] == b'!' { self.i = len; return Some(Tok::ExecComment); }
                self.i += 2;
                let mut depth = 1usize;
                while self.i < len && depth > 0 {
                    if b[self.i] == b'/' && self.i + 1 < len && b[self.i + 1] == b'*' { depth += 1; self.i += 2; }
                    else if b[self.i] == b'*' && self.i + 1 < len && b[self.i + 1] == b'/' { depth -= 1; self.i += 2; }
                    else { self.i += 1; }
                }
            } else { break; }
        }
        let (start, c) = (self.i, b[self.i]);
        // Oracle q'[...]' alternative quote
        if (c == b'q' || c == b'Q') && start + 2 < len && b[start + 1] == b'\'' {
            let close = match b[start + 2] { b'[' => b']', b'(' => b')', b'{' => b'}', b'<' => b'>', x => x };
            self.i = start + 3;
            while self.i + 1 < len && !(b[self.i] == close && b[self.i + 1] == b'\'') { self.i += 1; }
            self.i = (self.i + 2).min(len);
            return Some(Tok::Other);
        }
        // SQL Server [bracket] quoted identifiers (`]]` escapes `]`)
        if c == b'[' {
            self.i += 1;
            while self.i < len {
                if b[self.i] == b']' {
                    if self.i + 1 < len && b[self.i + 1] == b']' { self.i += 2; } else { self.i += 1; break; }
                } else { self.i += 1; }
            }
            return Some(Tok::Other);
        }
        // Quoted strings / identifiers
        if matches!(c, b'\'' | b'"' | b'`') {
            self.i += 1;
            while self.i < len {
                if c == b'\'' && b[self.i] == b'\\' && self.i + 1 < len { self.i += 2; }
                else if b[self.i] == c {
                    if self.i + 1 < len && b[self.i + 1] == c { self.i += 2; } else { self.i += 1; break; }
                } else { self.i += 1; }
            }
            return Some(Tok::Other);
        }
        // PostgreSQL $tag$...$tag$ dollar quote
        if c == b'$' {
            let mut j = start + 1;
            while j < len && (b[j].is_ascii_alphanumeric() || b[j] == b'_') { j += 1; }
            if j < len && b[j] == b'$' {
                let tag = &self.src[start..=j];
                self.i = self.src[j + 1..].find(tag).map_or(len, |rel| j + 1 + rel + tag.len());
                return Some(Tok::Other);
            }
            self.i += 1;
            return Some(Tok::Other);
        }
        if c == b';' { self.i += 1; return Some(Tok::Semi); }
        if c == b'(' { self.i += 1; return Some(Tok::LParen); }
        if c.is_ascii_alphabetic() || c == b'_' {
            self.i += 1;
            while self.i < len && (b[self.i].is_ascii_alphanumeric() || b[self.i] == b'_') { self.i += 1; }
            return Some(Tok::Word(&self.src[start..self.i]));
        }
        self.i += 1;
        Some(Tok::Other)
    }
}

fn is_modifying(w: &str) -> bool {
    matches!(
        w.to_ascii_uppercase().as_str(),
        "INSERT" | "UPDATE" | "DELETE" | "MERGE" | "CREATE" | "ALTER" | "DROP" | "TRUNCATE"
            | "REPLACE" | "GRANT" | "REVOKE" | "CALL" | "EXEC" | "EXECUTE" | "FUNCTION"
            | "PROCEDURE" | "COPY" | "DO" | "LOCK" | "SET" | "LOAD" | "VACUUM" | "INTO"
    )
}

/// Classifies `sql` as `Read` or `Mutation` while blocking multi-statement `;` smuggling,
/// nested block-comment smuggling, MySQL `/*!...*/`, writable CTEs, `EXPLAIN ANALYZE/INTO`,
/// `SELECT ... INTO`, and `FOR UPDATE/SHARE`.
pub fn classify(sql: &str) -> StatementKind {
    let mut sc = Scanner::new(sql);
    let first = loop {
        match sc.next_tok() {
            Some(Tok::LParen) => continue,
            Some(Tok::Word(w)) => break w.to_ascii_uppercase(),
            _ => return StatementKind::Mutation,
        }
    };
    if !matches!(first.as_str(), "SELECT" | "WITH" | "EXPLAIN" | "SHOW" | "DESCRIBE" | "DESC" | "VALUES") {
        return StatementKind::Mutation;
    }
    let (mut saw_semi, mut prev_for) = (false, false);
    while let Some(tok) = sc.next_tok() {
        if saw_semi { return StatementKind::Mutation; }
        match tok {
            Tok::ExecComment => return StatementKind::Mutation,
            Tok::Semi => saw_semi = true,
            Tok::Word(w) => {
                if first == "WITH" && is_modifying(w) { return StatementKind::Mutation; }
                if first == "EXPLAIN" && (w.eq_ignore_ascii_case("ANALYZE") || w.eq_ignore_ascii_case("ANALYSE") || is_modifying(w)) {
                    return StatementKind::Mutation;
                }
                if first == "SELECT" && (w.eq_ignore_ascii_case("INTO")
                    || (prev_for && matches!(w.to_ascii_uppercase().as_str(), "UPDATE" | "SHARE" | "NO" | "KEY")))
                {
                    return StatementKind::Mutation;
                }
                prev_for = w.eq_ignore_ascii_case("FOR");
            }
            Tok::LParen | Tok::Other => prev_for = false,
        }
    }
    StatementKind::Read
}

/// Recognizes standalone `COMMIT`/`END`/`ROLLBACK` while ignoring comments and rejecting savepoint/batch forms.
pub fn transaction_control(sql: &str) -> Option<&'static str> {
    let mut sc = Scanner::new(sql);
    let kind = match sc.next_tok()? {
        Tok::Word(w) if w.eq_ignore_ascii_case("COMMIT") || w.eq_ignore_ascii_case("END") => "commit",
        Tok::Word(w) if w.eq_ignore_ascii_case("ROLLBACK") => "rollback",
        _ => return None,
    };
    let mut saw_semi = false;
    while let Some(tok) = sc.next_tok() {
        if saw_semi { return None; }
        match tok {
            Tok::Semi => saw_semi = true,
            Tok::Word(w) if w.eq_ignore_ascii_case("WORK") || w.eq_ignore_ascii_case("TRANSACTION") || w.eq_ignore_ascii_case("TRAN") => {}
            _ => return None,
        }
    }
    Some(kind)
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
            "\u{FEFF}SELECT 'DELETE FROM t; DROP TABLE x' FROM dual",
            "# mysql comment\nSELECT 1",
            "SELECT [INTO], [DELETE] FROM [dbo].[users]",
        ] {
            assert_eq!(classify(sql), StatementKind::Read, "{sql}");
        }
    }

    #[test]
    fn mutations_and_unknowns() {
        for sql in [
            "insert into t values (1)", "UPDATE t SET a = 1", "delete from t", "drop table t",
            "alter table t add c int", "truncate table t", "begin null; end;",
            "merge into t using s on (1=1) when matched then update set a = 1",
            "", "-- only a comment", "selectx 1",
            "SELECT 1; DROP TABLE users",
            "/* /* */ SELECT */ DROP TABLE users",
            "/*!50000 INSERT INTO target */ SELECT * FROM src",
            "WITH d AS (DELETE FROM users RETURNING *) SELECT * FROM d",
            "WITH FUNCTION f RETURN NUMBER IS BEGIN DELETE FROM emp; RETURN 1; END; SELECT f() FROM dual",
            "EXPLAIN ANALYZE DELETE FROM users",
            "EXPLAIN PLAN INTO my_plan FOR SELECT 1 FROM dual",
            "SELECT * FROM users INTO OUTFILE '/tmp/x'",
            "SELECT * FROM users FOR UPDATE",
        ] {
            assert_eq!(classify(sql), StatementKind::Mutation, "{sql}");
        }
    }

    #[test]
    fn transaction_control_handles_comments_and_savepoints() {
        assert_eq!(transaction_control("COMMIT;"), Some("commit"));
        assert_eq!(transaction_control("/* c */ COMMIT WORK;"), Some("commit"));
        assert_eq!(transaction_control("-- note\nROLLBACK TRANSACTION"), Some("rollback"));
        assert_eq!(transaction_control("COMMIT TRAN;"), Some("commit"));
        assert_eq!(transaction_control("ROLLBACK TRAN"), Some("rollback"));
        assert_eq!(transaction_control("ROLLBACK\tTO\tsp1"), None);
        assert_eq!(transaction_control("ROLLBACK TO SAVEPOINT sp1"), None);
        assert_eq!(transaction_control("COMMIT; SELECT 1"), None);
        assert_eq!(transaction_control("ROLLBACK FORCE '1.2.3'"), None);
    }
}
