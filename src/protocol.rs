//! NDJSON RPC over stdin/stdout with single-pass zero-DOM serialization,
//! bounded worker pooling, panic isolation, and credential redaction.

use std::collections::HashMap;
use std::fmt;
use std::io::{self, BufRead, BufReader, BufWriter, Write};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{compiler_fence, AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex, MutexGuard};
use std::thread;

use async_trait::async_trait;
use futures_executor::block_on;
use serde::{Deserialize, Serialize};
use serde_json::{value::RawValue, Value as Json};

use crate::{
    api_compatible, ConnectionConfig, ConnectionId, ConnectionSummary, DatabaseDriver, DatabaseError,
    DatabaseKind, ExportedDdl, QueryId, QueryRequest, QueryResult, SchemaInfo, SchemaObject, Secret,
    TableDescription, TableDetails, TableInfo, API_VERSION,
};

const MAX_FRAME_BYTES: usize = 128 * 1024 * 1024;
const MAX_WORKERS: usize = 64;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> { m.lock().unwrap_or_else(|e| e.into_inner()) }
fn internal(msg: impl Into<String>) -> DatabaseError { DatabaseError::Internal { message: msg.into() } }

fn zeroize_bytes(bytes: &mut [u8]) {
    for b in bytes.iter_mut() { unsafe { std::ptr::write_volatile(b, 0) }; }
    compiler_fence(Ordering::SeqCst);
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
pub enum Call {
    Hello,
    Check,
    Connect { config: ConnectionConfig, password: Option<String> },
    TestConnection { config: ConnectionConfig, password: Option<String> },
    Disconnect { connection: ConnectionId },
    ListSchemas { connection: ConnectionId },
    ListTables { connection: ConnectionId, schema: String },
    ListViews { connection: ConnectionId, schema: String },
    DescribeTable { connection: ConnectionId, schema: String, table: String },
    ExecuteQuery { connection: ConnectionId, request: QueryRequest },
    CancelQuery { connection: ConnectionId, query: QueryId },
    DescribeDetails { connection: ConnectionId, schema: String, table: String },
    ObjectDdl { connection: ConnectionId, schema: String, name: String },
    SetAutoCommit { connection: ConnectionId, on: bool },
    Commit { connection: ConnectionId },
    Rollback { connection: ConnectionId },
    ListObjects { connection: ConnectionId, schema: String },
    ExportDdl { connection: ConnectionId, schema: String, kind: String, name: String },
}

impl Call {
    fn has_password(&self) -> bool {
        matches!(self, Self::Connect { password: Some(_), .. } | Self::TestConnection { password: Some(_), .. })
    }
}

/// Redacts `password` so `format!("{call:?}")` never leaks credentials.
impl fmt::Debug for Call {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Connect { config, password } => f.debug_struct("Connect").field("config", config).field("password", &password.as_ref().map(|_| "***")).finish(),
            Self::TestConnection { config, password } => f.debug_struct("TestConnection").field("config", config).field("password", &password.as_ref().map(|_| "***")).finish(),
            other => match serde_json::to_string(other) {
                Ok(s) => f.write_str(&s),
                Err(_) => f.write_str("Call(..)"),
            },
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Request { pub id: u64, #[serde(flatten)] pub call: Call }

#[derive(Debug, Serialize, Deserialize)]
pub struct Response {
    pub id: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ok: Option<Json>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<DatabaseError>,
}

#[derive(Serialize)]
struct OkFrame<'a, T: Serialize> { id: u64, ok: &'a T }
#[derive(Serialize)]
struct ErrFrame<'a> { id: u64, error: &'a DatabaseError }

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Hello { pub kind: DatabaseKind, pub api_version: String, pub driver_version: String }

fn encode_reply<T: Serialize>(id: u64, result: Result<T, DatabaseError>) -> Vec<u8> {
    let mut buf = Vec::with_capacity(256);
    let ser = match &result {
        Ok(ok) => serde_json::to_writer(&mut buf, &OkFrame { id, ok }),
        Err(error) => serde_json::to_writer(&mut buf, &ErrFrame { id, error }),
    };
    if let Err(err) = ser {
        buf.clear();
        let _ = serde_json::to_writer(&mut buf, &ErrFrame { id, error: &internal(format!("driver reply: {err}")) });
    }
    buf.push(b'\n');
    buf
}

fn handle_frame(d: &dyn DatabaseDriver, ver: &str, id: u64, call: Call) -> Vec<u8> {
    let sec = |p: Option<String>| p.map(Secret::new);
    match call {
        Call::Hello => encode_reply(id, Ok(Hello { kind: d.kind(), api_version: API_VERSION.into(), driver_version: ver.into() })),
        Call::Check => encode_reply(id, block_on(d.check())),
        Call::Connect { config, password } => encode_reply(id, block_on(d.connect(config, sec(password)))),
        Call::TestConnection { config, password } => encode_reply(id, block_on(d.test_connection(config, sec(password)))),
        Call::Disconnect { connection } => encode_reply(id, block_on(d.disconnect(&connection))),
        Call::ListSchemas { connection } => encode_reply(id, block_on(d.list_schemas(&connection))),
        Call::ListTables { connection, schema } => encode_reply(id, block_on(d.list_tables(&connection, &schema))),
        Call::ListViews { connection, schema } => encode_reply(id, block_on(d.list_views(&connection, &schema))),
        Call::DescribeTable { connection, schema, table } => encode_reply(id, block_on(d.describe_table(&connection, &schema, &table))),
        Call::ExecuteQuery { connection, request } => encode_reply(id, block_on(d.execute_query(&connection, request))),
        Call::CancelQuery { connection, query } => encode_reply(id, block_on(d.cancel_query(&connection, &query))),
        Call::DescribeDetails { connection, schema, table } => encode_reply(id, block_on(d.describe_details(&connection, &schema, &table))),
        Call::ObjectDdl { connection, schema, name } => encode_reply(id, block_on(d.object_ddl(&connection, &schema, &name))),
        Call::SetAutoCommit { connection, on } => encode_reply(id, block_on(d.set_auto_commit(&connection, on))),
        Call::Commit { connection } => encode_reply(id, block_on(d.commit(&connection))),
        Call::Rollback { connection } => encode_reply(id, block_on(d.rollback(&connection))),
        Call::ListObjects { connection, schema } => encode_reply(id, block_on(d.list_objects(&connection, &schema))),
        Call::ExportDdl { connection, schema, kind, name } => encode_reply(id, block_on(d.export_ddl(&connection, &schema, &kind, &name))),
    }
}

fn read_frame<R: BufRead>(reader: &mut R, buf: &mut Vec<u8>) -> io::Result<bool> {
    buf.clear();
    let (mut total, mut oversized) = (0usize, false);
    loop {
        let avail = reader.fill_buf()?;
        if avail.is_empty() {
            return if oversized { Err(io::Error::new(io::ErrorKind::InvalidData, "IPC frame exceeds 128 MiB limit")) } else { Ok(total > 0) };
        }
        let nl = avail.iter().position(|&b| b == b'\n');
        let take = nl.map_or(avail.len(), |p| p + 1);
        total += take;
        if total > MAX_FRAME_BYTES { oversized = true; buf.clear(); } else { buf.extend_from_slice(&avail[..take]); }
        reader.consume(take);
        if nl.is_some() {
            return if oversized { Err(io::Error::new(io::ErrorKind::InvalidData, "IPC frame exceeds 128 MiB limit")) } else { Ok(true) };
        }
    }
}

fn extract_id(bytes: &[u8]) -> u64 {
    #[derive(Deserialize)]
    struct IdOnly { id: u64 }
    serde_json::from_slice::<IdOnly>(bytes).map(|x| x.id).unwrap_or(0)
}

pub fn serve(driver: Arc<dyn DatabaseDriver>, driver_version: &str) -> io::Result<()> {
    serve_io(driver, driver_version, BufReader::with_capacity(64 * 1024, io::stdin().lock()), BufWriter::with_capacity(256 * 1024, io::stdout()))
}

pub fn serve_io<R: BufRead, W: Write + Send + 'static>(
    driver: Arc<dyn DatabaseDriver>,
    driver_version: &str,
    mut input: R,
    output: W,
) -> io::Result<()> {
    let output = Arc::new(Mutex::new(BufWriter::with_capacity(256 * 1024, output)));
    let (tx, rx) = mpsc::channel::<Request>();
    let (rx, busy, workers) = (Arc::new(Mutex::new(rx)), Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
    let version: Arc<str> = Arc::from(driver_version);
    let mut handles = Vec::new();

    let spawn_worker = |handles: &mut Vec<thread::JoinHandle<()>>| {
        workers.fetch_add(1, Ordering::SeqCst);
        let (rx, busy, d, out, ver) = (rx.clone(), busy.clone(), driver.clone(), output.clone(), version.clone());
        handles.push(thread::spawn(move || {
            loop {
                let req = match lock(&rx).recv() {
                    Ok(r) => r,
                    Err(_) => break,
                };
                busy.fetch_add(1, Ordering::SeqCst);
                let id = req.id;
                let frame = catch_unwind(AssertUnwindSafe(|| handle_frame(&*d, &ver, id, req.call)))
                    .unwrap_or_else(|_| encode_reply::<()>(id, Err(internal("driver panicked while handling request"))));
                let mut w = lock(&out);
                let _ = w.write_all(&frame).and_then(|_| w.flush());
                drop(w);
                busy.fetch_sub(1, Ordering::SeqCst);
            }
        }));
    };
    spawn_worker(&mut handles);
    spawn_worker(&mut handles);

    let mut raw = Vec::with_capacity(4096);
    let mut read_err = None;
    loop {
        match read_frame(&mut input, &mut raw) {
            Ok(false) => break,
            Err(e) if e.kind() == io::ErrorKind::InvalidData => {
                let frame = encode_reply::<()>(0, Err(internal(format!("bad request: {e}"))));
                let mut w = lock(&output);
                let _ = w.write_all(&frame).and_then(|_| w.flush());
                continue;
            }
            Err(e) => { read_err = Some(e); break; }
            Ok(true) if raw.iter().all(|b| b.is_ascii_whitespace()) => continue,
            Ok(true) => {}
        }
        let req: Request = match serde_json::from_slice(&raw) {
            Ok(r) => r,
            Err(e) => {
                let id = extract_id(&raw);
                zeroize_bytes(&mut raw);
                let frame = encode_reply::<()>(id, Err(internal(format!("bad request: {e}"))));
                let mut w = lock(&output);
                let _ = w.write_all(&frame).and_then(|_| w.flush());
                continue;
            }
        };
        if req.call.has_password() { zeroize_bytes(&mut raw); }
        let cur = workers.load(Ordering::SeqCst);
        if busy.load(Ordering::SeqCst) >= cur && cur < MAX_WORKERS { spawn_worker(&mut handles); }
        if tx.send(req).is_err() { break; }
        if raw.capacity() > 64 * 1024 { raw.clear(); raw.shrink_to(4096); }
    }
    drop(tx);
    for h in handles { let _ = h.join(); }
    read_err.map_or(Ok(()), Err)
}

#[derive(Deserialize)]
struct WireResponse { id: u64, #[serde(default)] ok: Option<Box<RawValue>>, #[serde(default)] error: Option<DatabaseError> }

pub struct Link {
    writer: Mutex<Option<Box<dyn Write + Send>>>,
    pending: Arc<Mutex<HashMap<u64, mpsc::Sender<WireResponse>>>>,
    alive: Arc<AtomicBool>,
    next: AtomicU64,
    child: Option<Mutex<Child>>,
}

impl Link {
    pub fn new(mut reader: impl BufRead + Send + 'static, writer: impl Write + Send + 'static, child: Option<Child>) -> Self {
        let pending: Arc<Mutex<HashMap<u64, mpsc::Sender<WireResponse>>>> = Arc::default();
        let alive = Arc::new(AtomicBool::new(true));
        let (p_ref, a_ref) = (pending.clone(), alive.clone());
        thread::spawn(move || {
            let mut buf = Vec::with_capacity(64 * 1024);
            loop {
                match read_frame(&mut reader, &mut buf) {
                    Ok(false) => break,
                    Err(e) if e.kind() == io::ErrorKind::InvalidData => continue,
                    Err(_) => break,
                    Ok(true) if buf.iter().all(|b| b.is_ascii_whitespace()) => continue,
                    Ok(true) => {}
                }
                let resp = serde_json::from_slice::<WireResponse>(&buf).unwrap_or_else(|e| WireResponse {
                    id: extract_id(&buf),
                    ok: None,
                    error: Some(internal(format!("malformed driver response: {e}"))),
                });
                if resp.id != 0 {
                    if let Some(ch) = lock(&p_ref).remove(&resp.id) { let _ = ch.send(resp); }
                }
                if buf.capacity() > 1024 * 1024 { buf.clear(); buf.shrink_to(64 * 1024); }
            }
            a_ref.store(false, Ordering::SeqCst);
            lock(&p_ref).clear();
        });
        Self { writer: Mutex::new(Some(Box::new(writer))), pending, alive, next: AtomicU64::new(1), child: child.map(Mutex::new) }
    }

    pub fn spawn(mut command: Command) -> io::Result<Self> {
        command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::inherit());
        let mut child = command.spawn()?;
        let (stdin, stdout) = (child.stdin.take().expect("piped stdin"), child.stdout.take().expect("piped stdout"));
        Ok(Self::new(BufReader::with_capacity(256 * 1024, stdout), stdin, Some(child)))
    }

    pub fn is_alive(&self) -> bool { self.alive.load(Ordering::SeqCst) }

    fn call_raw(&self, call: Call) -> Result<Option<Box<RawValue>>, DatabaseError> {
        let gone = || internal("驱动进程已退出");
        let (id, has_pw) = (self.next.fetch_add(1, Ordering::SeqCst), call.has_password());
        let (send, recv) = mpsc::channel();
        lock(&self.pending).insert(id, send);
        if !self.is_alive() { lock(&self.pending).remove(&id); return Err(gone()); }
        let mut buf = serde_json::to_vec(&Request { id, call }).map_err(|e| internal(e.to_string()))?;
        buf.push(b'\n');
        let ok = lock(&self.writer).as_mut().is_some_and(|w| w.write_all(&buf).and_then(|_| w.flush()).is_ok());
        if has_pw { zeroize_bytes(&mut buf); }
        if !ok { lock(&self.pending).remove(&id); return Err(gone()); }
        let resp = recv.recv().map_err(|_| gone())?;
        resp.error.map_or(Ok(resp.ok), Err)
    }

    pub fn call_typed<T: for<'de> Deserialize<'de>>(&self, call: Call) -> Result<T, DatabaseError> {
        let raw = self.call_raw(call)?;
        serde_json::from_str(raw.as_deref().map(RawValue::get).unwrap_or("null")).map_err(|e| internal(format!("driver reply: {e}")))
    }

    pub fn call(&self, call: Call) -> Result<Json, DatabaseError> { self.call_typed(call) }
}

impl Drop for Link {
    fn drop(&mut self) {
        if let Ok(mut w) = self.writer.lock() { *w = None; }
        if let Some(child) = &self.child {
            let mut c = lock(child);
            if matches!(c.try_wait(), Ok(None)) { let _ = c.kill(); }
            let _ = c.wait();
        }
    }
}

pub struct RemoteDriver {
    kind: DatabaseKind,
    connect: Box<dyn Fn() -> io::Result<Link> + Send + Sync>,
    link: Mutex<Option<(Arc<Link>, Hello)>>,
}

impl RemoteDriver {
    pub fn new(kind: DatabaseKind, connect: impl Fn() -> io::Result<Link> + Send + Sync + 'static) -> Self {
        Self { kind, connect: Box::new(connect), link: Mutex::new(None) }
    }
    pub fn process(kind: DatabaseKind, command: impl Fn() -> Command + Send + Sync + 'static) -> Self {
        Self::new(kind, move || Link::spawn(command()))
    }
    fn link_and_hello(&self) -> Result<(Arc<Link>, Hello), DatabaseError> {
        let mut slot = lock(&self.link);
        if let Some(pair) = slot.as_ref().filter(|(l, _)| l.is_alive()) { return Ok(pair.clone()); }
        let link = Arc::new((self.connect)().map_err(|e| internal(format!("无法启动驱动：{e}")))?);
        let hello: Hello = link.call_typed(Call::Hello).map_err(|e| internal(format!("驱动握手失败：{e}")))?;
        if hello.kind != self.kind { return Err(internal(format!("驱动报告的类型是 {:?}，不是 {:?}", hello.kind, self.kind))); }
        if !api_compatible(API_VERSION, &hello.api_version) { return Err(internal(format!("驱动接口版本 {} 与应用的 {API_VERSION} 不兼容", hello.api_version))); }
        *slot = Some((link.clone(), hello.clone()));
        Ok((link, hello))
    }
    pub fn hello(&self) -> Result<Hello, DatabaseError> { Ok(self.link_and_hello()?.1) }
    fn call<T: for<'de> Deserialize<'de>>(&self, call: Call) -> Result<T, DatabaseError> { self.link_and_hello()?.0.call_typed(call) }
}

fn pw(s: Option<Secret>) -> Option<String> { s.map(|x| x.expose().to_owned()) }

#[async_trait]
impl DatabaseDriver for RemoteDriver {
    fn kind(&self) -> DatabaseKind { self.kind }
    async fn connect(&self, config: ConnectionConfig, s: Option<Secret>) -> Result<ConnectionSummary, DatabaseError> { self.call(Call::Connect { config, password: pw(s) }) }
    async fn test_connection(&self, config: ConnectionConfig, s: Option<Secret>) -> Result<ConnectionSummary, DatabaseError> { self.call(Call::TestConnection { config, password: pw(s) }) }
    async fn disconnect(&self, c: &ConnectionId) -> Result<(), DatabaseError> { self.call(Call::Disconnect { connection: c.clone() }) }
    async fn list_schemas(&self, c: &ConnectionId) -> Result<Vec<SchemaInfo>, DatabaseError> { self.call(Call::ListSchemas { connection: c.clone() }) }
    async fn list_tables(&self, c: &ConnectionId, s: &str) -> Result<Vec<TableInfo>, DatabaseError> { self.call(Call::ListTables { connection: c.clone(), schema: s.into() }) }
    async fn list_views(&self, c: &ConnectionId, s: &str) -> Result<Vec<TableInfo>, DatabaseError> { self.call(Call::ListViews { connection: c.clone(), schema: s.into() }) }
    async fn describe_table(&self, c: &ConnectionId, s: &str, t: &str) -> Result<TableDescription, DatabaseError> { self.call(Call::DescribeTable { connection: c.clone(), schema: s.into(), table: t.into() }) }
    async fn execute_query(&self, c: &ConnectionId, request: QueryRequest) -> Result<QueryResult, DatabaseError> { self.call(Call::ExecuteQuery { connection: c.clone(), request }) }
    async fn cancel_query(&self, c: &ConnectionId, q: &QueryId) -> Result<(), DatabaseError> { self.call(Call::CancelQuery { connection: c.clone(), query: q.clone() }) }
    async fn check(&self) -> Result<String, DatabaseError> { self.call(Call::Check) }
    async fn describe_details(&self, c: &ConnectionId, s: &str, t: &str) -> Result<TableDetails, DatabaseError> { self.call(Call::DescribeDetails { connection: c.clone(), schema: s.into(), table: t.into() }) }
    async fn object_ddl(&self, c: &ConnectionId, s: &str, n: &str) -> Result<String, DatabaseError> { self.call(Call::ObjectDdl { connection: c.clone(), schema: s.into(), name: n.into() }) }
    async fn set_auto_commit(&self, c: &ConnectionId, on: bool) -> Result<(), DatabaseError> { self.call(Call::SetAutoCommit { connection: c.clone(), on }) }
    async fn commit(&self, c: &ConnectionId) -> Result<(), DatabaseError> { self.call(Call::Commit { connection: c.clone() }) }
    async fn rollback(&self, c: &ConnectionId) -> Result<(), DatabaseError> { self.call(Call::Rollback { connection: c.clone() }) }
    async fn list_objects(&self, c: &ConnectionId, s: &str) -> Result<Vec<SchemaObject>, DatabaseError> { self.call(Call::ListObjects { connection: c.clone(), schema: s.into() }) }
    async fn export_ddl(&self, c: &ConnectionId, s: &str, k: &str, n: &str) -> Result<ExportedDdl, DatabaseError> { self.call(Call::ExportDdl { connection: c.clone(), schema: s.into(), kind: k.into(), name: n.into() }) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{pipe, BufReader};
    use std::sync::Condvar;
    use std::time::Duration;

    #[derive(Default)]
    struct Fake { cancelled: (Mutex<bool>, Condvar) }

    #[async_trait]
    impl DatabaseDriver for Fake {
        fn kind(&self) -> DatabaseKind { DatabaseKind::Oracle }
        async fn connect(&self, _: ConnectionConfig, secret: Option<Secret>) -> Result<ConnectionSummary, DatabaseError> {
            match secret.as_ref().map(Secret::expose) {
                Some("pw") => Ok(ConnectionSummary { id: ConnectionId("c1".into()), kind: DatabaseKind::Oracle, server_version: None }),
                _ => Err(DatabaseError::AuthenticationFailed),
            }
        }
        async fn test_connection(&self, c: ConnectionConfig, s: Option<Secret>) -> Result<ConnectionSummary, DatabaseError> { self.connect(c, s).await }
        async fn disconnect(&self, _: &ConnectionId) -> Result<(), DatabaseError> { Ok(()) }
        async fn list_schemas(&self, _: &ConnectionId) -> Result<Vec<SchemaInfo>, DatabaseError> { Ok(vec![SchemaInfo { name: "HR".into() }]) }
        async fn list_tables(&self, _: &ConnectionId, _: &str) -> Result<Vec<TableInfo>, DatabaseError> { Ok(vec![]) }
        async fn list_views(&self, _: &ConnectionId, _: &str) -> Result<Vec<TableInfo>, DatabaseError> { Ok(vec![]) }
        async fn describe_table(&self, _: &ConnectionId, _: &str, _: &str) -> Result<TableDescription, DatabaseError> { Err(internal("no")) }
        async fn execute_query(&self, _: &ConnectionId, req: QueryRequest) -> Result<QueryResult, DatabaseError> {
            if req.sql == "PANIC" { panic!("boom"); }
            let (lock, wake) = &self.cancelled;
            let guard = wake.wait_timeout_while(lock.lock().unwrap(), Duration::from_secs(5), |c| !*c).unwrap();
            if *guard.0 { Err(DatabaseError::Cancelled { query: QueryId("q".into()) }) } else { Err(internal("never cancelled")) }
        }
        async fn cancel_query(&self, _: &ConnectionId, _: &QueryId) -> Result<(), DatabaseError> {
            *self.cancelled.0.lock().unwrap() = true;
            self.cancelled.1.notify_all();
            Ok(())
        }
        async fn check(&self) -> Result<String, DatabaseError> { Ok("client 19.8".into()) }
    }

    fn remote() -> RemoteDriver {
        RemoteDriver::new(DatabaseKind::Oracle, || {
            let (to_r, to_w) = pipe()?;
            let (from_r, from_w) = pipe()?;
            thread::spawn(move || { let _ = serve_io(Arc::new(Fake::default()), "0.1.0", BufReader::new(to_r), from_w); });
            Ok(Link::new(BufReader::new(from_r), to_w, None))
        })
    }

    #[test]
    fn calls_errors_and_secrets_cross_the_process_boundary() {
        let driver = remote();
        assert_eq!(driver.hello().unwrap().driver_version, "0.1.0");
        assert_eq!(block_on(driver.check()).unwrap(), "client 19.8");
        let cfg = ConnectionConfig::Oracle { host: "h".into(), port: 1521, service_name: "S".into(), connect_by: Default::default(), user: "u".into(), ssl_mode: None };
        assert!(matches!(block_on(driver.connect(cfg.clone(), Some(Secret::new("wrong")))), Err(DatabaseError::AuthenticationFailed)));
        let summary = block_on(driver.connect(cfg, Some(Secret::new("pw")))).unwrap();
        assert_eq!(block_on(driver.list_schemas(&summary.id)).unwrap()[0].name, "HR");
        let panic_res = block_on(driver.execute_query(&summary.id, QueryRequest { query_id: QueryId("p".into()), sql: "PANIC".into(), max_rows: 1, allow_mutation: false }));
        assert!(matches!(panic_res, Err(DatabaseError::Internal { .. })));
    }

    #[test]
    fn a_cancel_reaches_a_running_query() {
        let driver = Arc::new(remote());
        let d = driver.clone();
        let query = thread::spawn(move || block_on(d.execute_query(&ConnectionId("c1".into()), QueryRequest { query_id: QueryId("q".into()), sql: "SELECT 1".into(), max_rows: 10, allow_mutation: false })));
        thread::sleep(Duration::from_millis(50));
        block_on(driver.cancel_query(&ConnectionId("c1".into()), &QueryId("q".into()))).unwrap();
        assert!(matches!(query.join().unwrap(), Err(DatabaseError::Cancelled { .. })));
    }

    #[test]
    fn api_versions_match_by_major_or_zero_minor() {
        assert!(api_compatible("0.1.0", "0.1.4"));
        assert!(!api_compatible("0.1.0", "0.2.0"));
        assert!(api_compatible("1.0.0", "1.9.0"));
        assert!(!api_compatible("1.0.0", "2.0.0"));
        assert!(!api_compatible("1.garbage", "1.0.0"));
        assert!(!api_compatible("0.1.garbage", "0.1.0"));
    }

    #[test]
    fn call_debug_redacts_passwords_and_malformed_response_never_deadlocks() {
        let call = Call::Connect { config: ConnectionConfig::Sqlite { path: "a.db".into(), read_only: true }, password: Some("SuperSecret123".into()) };
        assert!(!format!("{call:?}").contains("SuperSecret123"));
        let (to_r, mut to_w) = pipe().unwrap();
        let (_from_r, from_w) = pipe().unwrap();
        let link = Link::new(BufReader::new(to_r), from_w, None);
        let t = thread::spawn(move || {
            thread::sleep(Duration::from_millis(20));
            let _ = to_w.write_all(b"{\"id\":1,\"error\":{\"code\":\"unknownConnection\"}}\n");
            let _ = to_w.flush();
        });
        assert!(matches!(link.call_typed::<()>(Call::Check), Err(DatabaseError::Internal { .. })));
        let _ = t.join();
    }
}
