use std::io::{pipe, BufReader, Write};
use std::path::PathBuf;
use std::sync::Arc;
use std::thread;

use async_trait::async_trait;
use docklet_driver_api::protocol::{serve_io, Call, Link};
use docklet_driver_api::statement::{classify, transaction_control, StatementKind};
use docklet_driver_api::*;

struct Rng(u64);
impl Rng {
    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn range(&mut self, n: usize) -> usize { (self.next_u64() as usize) % n }
    fn pick<'a, T>(&mut self, slice: &'a [T]) -> &'a T { &slice[self.range(slice.len())] }
    fn ascii_token(&mut self, min_len: usize, max_len: usize) -> String {
        const ALPH: &[u8] = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789_-!@#$%^&*()";
        let len = min_len + self.range(max_len - min_len + 1);
        (0..len).map(|_| ALPH[self.range(ALPH.len())] as char).collect()
    }
    fn rand_case(&mut self, s: &str) -> String {
        s.chars().map(|c| if self.next_u64() & 1 == 0 { c.to_ascii_lowercase() } else { c.to_ascii_uppercase() }).collect()
    }
}

#[test]
fn prop_sqlite_config_read_only_roundtrip_camel_and_snake() {
    let mut rng = Rng(0xA11CE_001);
    for _ in 0..100 {
        let path = PathBuf::from(format!("/tmp/{}.db", rng.ascii_token(3, 12)));
        let ro = rng.next_u64() & 1 == 0;
        let cfg = ConnectionConfig::Sqlite { path: path.clone(), read_only: ro };
        let val = serde_json::to_value(&cfg).unwrap();
        assert_eq!(val["readOnly"], serde_json::json!(ro), "must serialize camelCase readOnly");
        assert!(val.get("read_only").is_none());
        let round: ConnectionConfig = serde_json::from_value(val).unwrap();
        assert_eq!(round, cfg);
        // Legacy snake_case must also deserialize accurately without silently dropping read_only=true.
        let legacy = serde_json::json!({"kind": "sqlite", "path": path, "read_only": ro});
        let from_legacy: ConnectionConfig = serde_json::from_value(legacy).unwrap();
        assert_eq!(from_legacy, cfg);
    }
}

#[test]
fn prop_query_error_sql_state_roundtrip_camel_and_snake() {
    let mut rng = Rng(0xA11CE_002);
    for i in 0..100 {
        let state = if i % 5 == 0 { None } else { Some(format!("ORA-{:05}", rng.range(99999))) };
        let err = DatabaseError::Query { message: format!("err {}", rng.ascii_token(4, 16)), sql_state: state.clone() };
        let val = serde_json::to_value(&err).unwrap();
        if let Some(ref st) = state {
            assert_eq!(val["sqlState"], serde_json::json!(st));
        }
        assert_eq!(serde_json::from_value::<DatabaseError>(val).unwrap(), err);
        let snake = serde_json::json!({"code": "query", "message": "m", "sql_state": state});
        assert_eq!(serde_json::from_value::<DatabaseError>(snake).unwrap(), DatabaseError::Query { message: "m".into(), sql_state: state });
    }
}

#[test]
fn prop_value_float_json_always_deserializable() {
    let mut rng = Rng(0xA11CE_003);
    let specials = [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 0.0, -0.0, f64::MIN, f64::MAX, f64::EPSILON];
    for &f in &specials {
        let s = serde_json::to_string(&Value::Float(f)).unwrap();
        let back: Value = serde_json::from_str(&s).unwrap();
        if f.is_finite() {
            assert!(matches!(back, Value::Float(_)), "finite {f} -> {back:?}");
        } else {
            assert!(matches!(back, Value::Text(_)), "non-finite {f} -> {back:?}");
        }
    }
    for _ in 0..200 {
        let bits = rng.next_u64();
        let f = f64::from_bits(bits);
        let s = serde_json::to_string(&Value::Float(f)).unwrap();
        let back: Value = serde_json::from_str(&s).unwrap();
        if f.is_finite() { assert!(matches!(back, Value::Float(_))); } else { assert!(matches!(back, Value::Text(_))); }
    }
}

#[test]
fn prop_secret_and_call_debug_never_leak_passwords() {
    let mut rng = Rng(0xA11CE_004);
    for _ in 0..200 {
        let pw = format!("PW_{}", rng.ascii_token(8, 24));
        let secret = Secret::new(pw.clone());
        assert!(!format!("{secret:?}").contains(&pw));
        assert_eq!(secret.expose(), pw);
        let cfg = ConnectionConfig::Postgres { host: "db".into(), port: 5432, database: "app".into(), user: "u".into(), ssl_mode: None };
        for call in [
            Call::Connect { config: cfg.clone(), password: Some(pw.clone()) },
            Call::TestConnection { config: cfg, password: Some(pw.clone()) },
        ] {
            let dbg = format!("{call:?}");
            assert!(!dbg.contains(&pw), "Call::Debug leaked password: {dbg}");
            assert!(dbg.contains("***"));
        }
    }
}

#[test]
fn prop_semver_compatibility_axioms_and_garbage_rejection() {
    let mut rng = Rng(0xA11CE_005);
    for _ in 0..200 {
        let (m1, n1, p1) = (rng.range(4), rng.range(5), rng.range(20));
        let (m2, n2, p2) = (rng.range(4), rng.range(5), rng.range(20));
        let a = format!("{m1}.{n1}.{p1}");
        let b = format!("{m2}.{n2}.{p2}");
        assert!(api_compatible(&a, &a), "reflexive failed for {a}");
        assert_eq!(api_compatible(&a, &b), api_compatible(&b, &a), "symmetry failed for {a} vs {b}");
        let expected = if m1 == 0 && m2 == 0 { n1 == n2 } else { m1 == m2 };
        assert_eq!(api_compatible(&a, &b), expected, "{a} vs {b}");
    }
    for bad in ["", "1", "1.garbage", "0.1.garbage", "1.2.3.4", "x.y.z", "0..1", "1.-2.3"] {
        assert!(!api_compatible(bad, "0.1.0"), "should reject {bad}");
        assert!(!api_compatible("1.0.0", bad), "should reject {bad}");
    }
}

#[test]
fn prop_statement_classifier_adversarial_mutations_blocked() {
    let mut rng = Rng(0xA11CE_006);
    let prefixes = ["", "\u{FEFF}", "  \t\n ", "-- line\n", "# hash\n", "/* c */ ", "/* a /* b */ c */ "];
    let dmls = ["DROP TABLE t", "DELETE FROM t", "INSERT INTO t VALUES (1)", "UPDATE t SET a = 1", "TRUNCATE TABLE t"];
    for _ in 0..200 {
        let p = *rng.pick(&prefixes);
        let picked = *rng.pick(&dmls);
        let dml = rng.rand_case(picked);
        // Multi-statement smuggling
        assert_eq!(classify(&format!("{p}SELECT 1; {dml}")), StatementKind::Mutation);
        // Nested block comment smuggling
        assert_eq!(classify(&format!("/* /* */ SELECT */ {dml}")), StatementKind::Mutation);
        // MySQL executable comment
        assert_eq!(classify(&format!("{p}/*!50000 {dml} */ SELECT 1")), StatementKind::Mutation);
        // Writable CTE & Oracle WITH FUNCTION
        assert_eq!(classify(&format!("{p}WITH x AS ({dml} RETURNING *) SELECT * FROM x")), StatementKind::Mutation);
        assert_eq!(classify(&format!("{p}WITH FUNCTION f RETURN INT IS BEGIN RETURN 1; END; SELECT f() FROM dual")), StatementKind::Mutation);
        // EXPLAIN ANALYZE & EXPLAIN PLAN INTO
        assert_eq!(classify(&format!("{p}EXPLAIN ANALYZE SELECT 1")), StatementKind::Mutation);
        assert_eq!(classify(&format!("{p}EXPLAIN PLAN INTO custom_tbl FOR SELECT 1 FROM dual")), StatementKind::Mutation);
        // SELECT ... INTO & FOR UPDATE / FOR SHARE
        assert_eq!(classify(&format!("{p}SELECT * INTO backup_t FROM users")), StatementKind::Mutation);
        assert_eq!(classify(&format!("{p}SELECT * FROM users FOR UPDATE")), StatementKind::Mutation);
        assert_eq!(classify(&format!("{p}SELECT * FROM users FOR SHARE")), StatementKind::Mutation);

        // Safe reads containing mutation keywords INSIDE string literals must still be Read.
        assert_eq!(classify(&format!("{p}SELECT '{dml}; DROP TABLE x' FROM t")), StatementKind::Read);
        assert_eq!(classify(&format!("{p}SELECT q'[{dml};]' FROM dual")), StatementKind::Read);
        assert_eq!(classify(&format!("{p}SELECT $tag${dml};$tag$ FROM t")), StatementKind::Read);
    }
}

#[test]
fn prop_transaction_control_comments_and_savepoints() {
    let mut rng = Rng(0xA11CE_007);
    let comments = ["", "-- note\n", "/* c */ ", "/* a /* b */ */ "];
    let ws = [" ", "\t", "\n", " \t "];
    for _ in 0..100 {
        let c = *rng.pick(&comments);
        let w = *rng.pick(&ws);
        let commit = rng.rand_case("COMMIT");
        let rollback = rng.rand_case("ROLLBACK");
        assert_eq!(transaction_control(&format!("{c}{commit};")), Some("commit"));
        assert_eq!(transaction_control(&format!("{c}{commit}{w}WORK;")), Some("commit"));
        assert_eq!(transaction_control(&format!("{c}{rollback}{w}TRANSACTION")), Some("rollback"));
        // Savepoint rollbacks & multi-statements must NOT be intercepted as full-tx end.
        assert_eq!(transaction_control(&format!("{c}{rollback}{w}TO{w}sp1")), None);
        assert_eq!(transaction_control(&format!("{c}{rollback}{w}TO{w}SAVEPOINT{w}sp1")), None);
        assert_eq!(transaction_control(&format!("{c}{commit}; SELECT 1")), None);
    }
}

#[test]
fn prop_ipc_fuzz_never_deadlocks_on_garbage_or_panic() {
    struct FuzzDriver;
    #[async_trait]
    impl DatabaseDriver for FuzzDriver {
        fn kind(&self) -> DatabaseKind { DatabaseKind::Sqlite }
        async fn connect(&self, _: ConnectionConfig, _: Option<Secret>) -> Result<ConnectionSummary, DatabaseError> {
            Ok(ConnectionSummary { id: ConnectionId("c1".into()), kind: DatabaseKind::Sqlite, server_version: None })
        }
        async fn test_connection(&self, c: ConnectionConfig, s: Option<Secret>) -> Result<ConnectionSummary, DatabaseError> { self.connect(c, s).await }
        async fn disconnect(&self, _: &ConnectionId) -> Result<(), DatabaseError> { Ok(()) }
        async fn list_schemas(&self, _: &ConnectionId) -> Result<Vec<SchemaInfo>, DatabaseError> { Ok(vec![]) }
        async fn list_tables(&self, _: &ConnectionId, _: &str) -> Result<Vec<TableInfo>, DatabaseError> { Ok(vec![]) }
        async fn list_views(&self, _: &ConnectionId, _: &str) -> Result<Vec<TableInfo>, DatabaseError> { Ok(vec![]) }
        async fn describe_table(&self, _: &ConnectionId, _: &str, _: &str) -> Result<TableDescription, DatabaseError> { panic!("boom") }
        async fn execute_query(&self, _: &ConnectionId, _: QueryRequest) -> Result<QueryResult, DatabaseError> { panic!("boom") }
        async fn cancel_query(&self, _: &ConnectionId, _: &QueryId) -> Result<(), DatabaseError> { Ok(()) }
    }

    let (to_r, mut to_w) = pipe().unwrap();
    let (from_r, from_w) = pipe().unwrap();
    let srv = thread::spawn(move || serve_io(Arc::new(FuzzDriver), "0.1.3", BufReader::new(to_r), from_w));

    // Send blank lines, invalid UTF-8, bad JSON with id, bad JSON without id, panic call, and valid hello.
    let payloads: &[&[u8]] = &[
        b"\n   \t\n",
        b"\xff\xfe\xfd\n",
        b"{\"id\":42,\"op\":\"bad\"}\n",
        b"not json at all\n",
        b"{\"id\":43,\"op\":\"describeTable\",\"connection\":\"c1\",\"schema\":\"s\",\"table\":\"t\"}\n",
        b"{\"id\":44,\"op\":\"hello\"}\n",
    ];
    for p in payloads { to_w.write_all(p).unwrap(); }
    to_w.flush().unwrap();
    drop(to_w);

    let mut out = String::new();
    std::io::Read::read_to_string(&mut BufReader::new(from_r), &mut out).unwrap();
    srv.join().unwrap().unwrap();
    let lines: Vec<serde_json::Value> = out.lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    // IDs 42, 43 (panic -> Internal), and 44 (hello -> ok) must all be answered cleanly.
    assert!(lines.iter().any(|v| v["id"] == 42 && v["error"]["code"] == "internal"));
    assert!(lines.iter().any(|v| v["id"] == 43 && v["error"]["code"] == "internal"));
    assert!(lines.iter().any(|v| v["id"] == 44 && v["ok"]["kind"] == "sqlite"));

    // Verify Link still cleanly fails instead of hanging on malformed replies with valid id.
    let (l_r, mut l_w) = pipe().unwrap();
    let (_d_r, d_w) = pipe().unwrap();
    let link = Link::new(BufReader::new(l_r), d_w, None);
    let t = thread::spawn(move || {
        let _ = l_w.write_all(b"   \n\xff\xfe\n{\"id\":1,\"error\":{\"code\":\"unknownConnection\"}}\n");
        let _ = l_w.flush();
    });
    assert!(matches!(link.call_typed::<()>(Call::Check), Err(DatabaseError::Internal { .. })));
    let _ = t.join();
}
