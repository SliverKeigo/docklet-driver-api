//! Drivers as processes. A driver ships as an executable that calls [`serve`]:
//! it reads one JSON [`Request`] per line on stdin and writes one JSON
//! [`Response`] per line on stdout, answering each on a thread of its own (so
//! a cancel reaches a running query). The app talks to it through
//! [`RemoteDriver`], itself a [`DatabaseDriver`].
//!
//! A process per driver keeps a driver's crash (its client library's) out of
//! the app, and lets drivers be built and installed apart from it, with no
//! shared Rust ABI.

use std::collections::HashMap;
use std::io::{self, BufRead, BufReader, Write};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread;

use async_trait::async_trait;
use futures_executor::block_on;
use serde::{Deserialize, Serialize};
use serde_json::{value::RawValue, Value as Json};

use crate::{
    api_compatible, ConnectionConfig, ConnectionId, ConnectionSummary, DatabaseDriver, DatabaseError, DatabaseKind,
    QueryId, QueryRequest, QueryResult, SchemaInfo, Secret, TableDescription, TableDetails, TableInfo, API_VERSION,
    SchemaObject, ExportedDdl,
};

/// One call of [`DatabaseDriver`], or the handshake.
#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
pub enum Call {
    /// Answered with [`Hello`].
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

#[derive(Debug, Serialize, Deserialize)]
pub struct Request {
    pub id: u64,
    #[serde(flatten)]
    pub call: Call,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Response {
    pub id: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ok: Option<Json>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<DatabaseError>,
}

/// What a driver process says of itself first.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Hello {
    pub kind: DatabaseKind,
    pub api_version: String,
    pub driver_version: String,
}

fn internal(message: impl Into<String>) -> DatabaseError {
    DatabaseError::Internal { message: message.into() }
}

fn to_json<T: Serialize>(value: T) -> Result<Json, DatabaseError> {
    serde_json::to_value(value).map_err(|e| internal(format!("driver reply: {e}")))
}

fn handle(driver: &dyn DatabaseDriver, driver_version: &str, call: Call) -> Result<Json, DatabaseError> {
    let secret = |password: Option<String>| password.map(Secret::new);
    match call {
        Call::Hello => to_json(Hello {
            kind: driver.kind(),
            api_version: API_VERSION.to_owned(),
            driver_version: driver_version.to_owned(),
        }),
        Call::Check => to_json(block_on(driver.check())?),
        Call::Connect { config, password } => to_json(block_on(driver.connect(config, secret(password)))?),
        Call::TestConnection { config, password } => {
            to_json(block_on(driver.test_connection(config, secret(password)))?)
        }
        Call::Disconnect { connection } => to_json(block_on(driver.disconnect(&connection))?),
        Call::ListSchemas { connection } => to_json(block_on(driver.list_schemas(&connection))?),
        Call::ListTables { connection, schema } => to_json(block_on(driver.list_tables(&connection, &schema))?),
        Call::ListViews { connection, schema } => to_json(block_on(driver.list_views(&connection, &schema))?),
        Call::DescribeTable { connection, schema, table } => {
            to_json(block_on(driver.describe_table(&connection, &schema, &table))?)
        }
        Call::ExecuteQuery { connection, request } => to_json(block_on(driver.execute_query(&connection, request))?),
        Call::CancelQuery { connection, query } => to_json(block_on(driver.cancel_query(&connection, &query))?),
        Call::DescribeDetails { connection, schema, table } => {
            to_json(block_on(driver.describe_details(&connection, &schema, &table))?)
        }
        Call::ObjectDdl { connection, schema, name } => to_json(block_on(driver.object_ddl(&connection, &schema, &name))?),
        Call::SetAutoCommit { connection, on } => to_json(block_on(driver.set_auto_commit(&connection, on))?),
        Call::Commit { connection } => to_json(block_on(driver.commit(&connection))?),
        Call::Rollback { connection } => to_json(block_on(driver.rollback(&connection))?),
        Call::ListObjects { connection, schema } => to_json(block_on(driver.list_objects(&connection, &schema))?),
        Call::ExportDdl { connection, schema, kind, name } => {
            to_json(block_on(driver.export_ddl(&connection, &schema, &kind, &name))?)
        }
    }
}

/// A driver executable's `main`: serves `driver` on stdin and stdout until stdin closes.
pub fn serve(driver: Arc<dyn DatabaseDriver>, driver_version: &str) -> io::Result<()> {
    serve_io(driver, driver_version, io::stdin().lock(), io::stdout())
}

/// [`serve`] over any pair of streams.
pub fn serve_io<R: BufRead, W: Write + Send + 'static>(
    driver: Arc<dyn DatabaseDriver>,
    driver_version: &str,
    input: R,
    output: W,
) -> io::Result<()> {
    let output = Arc::new(Mutex::new(output));
    let write = |output: &Mutex<W>, response: &Response| {
        let mut out = output.lock().expect("driver output lock");
        let _ = serde_json::to_writer(&mut *out, response);
        let _ = out.write_all(b"\n");
        let _ = out.flush();
    };
    for line in input.lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let request: Request = match serde_json::from_str(&line) {
            Ok(request) => request,
            Err(error) => {
                // Answer what can be answered: the id, if the line has one.
                let id = serde_json::from_str::<Json>(&line).ok().and_then(|v| v["id"].as_u64()).unwrap_or(0);
                write(&output, &Response { id, ok: None, error: Some(internal(format!("bad request: {error}"))) });
                continue;
            }
        };
        let (driver, output, version) = (driver.clone(), output.clone(), driver_version.to_owned());
        thread::spawn(move || {
            let response = match handle(&*driver, &version, request.call) {
                Ok(ok) => Response { id: request.id, ok: Some(ok), error: None },
                Err(error) => Response { id: request.id, ok: None, error: Some(error) },
            };
            write(&output, &response);
        });
    }
    Ok(())
}

#[derive(Deserialize)]
struct WireResponse {
    id: u64,
    #[serde(default)]
    ok: Option<Box<RawValue>>,
    #[serde(default)]
    error: Option<DatabaseError>,
}

/// The app's end of one driver process (or of any pair of streams).
pub struct Link {
    writer: Mutex<Box<dyn Write + Send>>,
    pending: Arc<Mutex<HashMap<u64, mpsc::Sender<WireResponse>>>>,
    alive: Arc<AtomicBool>,
    next: AtomicU64,
    child: Option<Mutex<Child>>,
}

impl Link {
    pub fn new(mut reader: impl BufRead + Send + 'static, writer: impl Write + Send + 'static, child: Option<Child>) -> Self {
        let pending: Arc<Mutex<HashMap<u64, mpsc::Sender<WireResponse>>>> = Arc::default();
        let alive = Arc::new(AtomicBool::new(true));
        let (pending_reader, alive_reader) = (pending.clone(), alive.clone());
        thread::spawn(move || {
            let mut line = String::with_capacity(64 * 1024);
            loop {
                line.clear();
                match reader.read_line(&mut line) {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {}
                }
                let Ok(response) = serde_json::from_str::<WireResponse>(&line) else { continue };
                if let Some(waiting) = pending_reader.lock().expect("pending lock").remove(&response.id) {
                    let _ = waiting.send(response);
                }
            }
            // Gone: every call still waiting fails (its sender dropped).
            alive_reader.store(false, Ordering::SeqCst);
            pending_reader.lock().expect("pending lock").clear();
        });
        Self {
            writer: Mutex::new(Box::new(writer)),
            pending,
            alive,
            next: AtomicU64::new(1),
            child: child.map(Mutex::new),
        }
    }

    /// Starts `command` as a driver process.
    pub fn spawn(mut command: Command) -> io::Result<Self> {
        command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::inherit());
        let mut child = command.spawn()?;
        let stdin = child.stdin.take().expect("piped stdin");
        let stdout = child.stdout.take().expect("piped stdout");
        Ok(Self::new(BufReader::with_capacity(256 * 1024, stdout), stdin, Some(child)))
    }

    pub fn is_alive(&self) -> bool {
        self.alive.load(Ordering::SeqCst)
    }

    fn call_raw(&self, call: Call) -> Result<Option<Box<RawValue>>, DatabaseError> {
        let gone = || internal("驱动进程已退出");
        let id = self.next.fetch_add(1, Ordering::SeqCst);
        let (send, receive) = mpsc::channel();
        self.pending.lock().expect("pending lock").insert(id, send);
        if !self.is_alive() {
            self.pending.lock().expect("pending lock").remove(&id);
            return Err(gone());
        }
        let line = serde_json::to_string(&Request { id, call }).map_err(|e| internal(e.to_string()))?;
        {
            let mut writer = self.writer.lock().expect("driver input lock");
            if writer.write_all(line.as_bytes()).and_then(|_| writer.write_all(b"\n")).and_then(|_| writer.flush()).is_err() {
                self.pending.lock().expect("pending lock").remove(&id);
                return Err(gone());
            }
        }
        let response = receive.recv().map_err(|_| gone())?;
        match response.error {
            Some(error) => Err(error),
            None => Ok(response.ok),
        }
    }

    pub fn call_typed<T: for<'de> Deserialize<'de>>(&self, call: Call) -> Result<T, DatabaseError> {
        let raw = self.call_raw(call)?;
        let json = raw.as_deref().map(RawValue::get).unwrap_or("null");
        serde_json::from_str(json).map_err(|e| internal(format!("driver reply: {e}")))
    }

    pub fn call(&self, call: Call) -> Result<Json, DatabaseError> {
        self.call_typed(call)
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        if let Some(child) = &self.child {
            let mut child = child.lock().expect("child lock");
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

type Connector = Box<dyn Fn() -> io::Result<Link> + Send + Sync>;

/// A driver in another process, started on first use and again after it exits.
pub struct RemoteDriver {
    kind: DatabaseKind,
    connect: Connector,
    link: Mutex<Option<Arc<Link>>>,
}

impl RemoteDriver {
    /// `connect` makes a new link (starts the process); its [`Hello`] must name `kind`.
    pub fn new(kind: DatabaseKind, connect: impl Fn() -> io::Result<Link> + Send + Sync + 'static) -> Self {
        Self { kind, connect: Box::new(connect), link: Mutex::new(None) }
    }

    /// The process for `command`.
    pub fn process(kind: DatabaseKind, command: impl Fn() -> Command + Send + Sync + 'static) -> Self {
        Self::new(kind, move || Link::spawn(command()))
    }

    fn link(&self) -> Result<Arc<Link>, DatabaseError> {
        let mut slot = self.link.lock().expect("link lock");
        if let Some(link) = slot.as_ref().filter(|l| l.is_alive()) {
            return Ok(link.clone());
        }
        let link = Arc::new((self.connect)().map_err(|e| internal(format!("无法启动驱动：{e}")))?);
        let hello: Hello = link
            .call_typed(Call::Hello)
            .map_err(|e| internal(format!("驱动握手失败：{e}")))?;
        if hello.kind != self.kind {
            return Err(internal(format!("驱动报告的类型是 {:?}，不是 {:?}", hello.kind, self.kind)));
        }
        if !api_compatible(API_VERSION, &hello.api_version) {
            return Err(internal(format!("驱动接口版本 {} 与应用的 {API_VERSION} 不兼容", hello.api_version)));
        }
        *slot = Some(link.clone());
        Ok(link)
    }

    /// The handshake, starting the process if needed.
    pub fn hello(&self) -> Result<Hello, DatabaseError> {
        self.link()?.call_typed(Call::Hello)
    }

    fn call<T: for<'de> Deserialize<'de>>(&self, call: Call) -> Result<T, DatabaseError> {
        self.link()?.call_typed(call)
    }
}

fn password(secret: Option<Secret>) -> Option<String> {
    secret.map(|s| s.expose().to_owned())
}

#[async_trait]
impl DatabaseDriver for RemoteDriver {
    fn kind(&self) -> DatabaseKind {
        self.kind
    }
    async fn connect(&self, config: ConnectionConfig, secret: Option<Secret>) -> Result<ConnectionSummary, DatabaseError> {
        self.call(Call::Connect { config, password: password(secret) })
    }
    async fn test_connection(&self, config: ConnectionConfig, secret: Option<Secret>) -> Result<ConnectionSummary, DatabaseError> {
        self.call(Call::TestConnection { config, password: password(secret) })
    }
    async fn disconnect(&self, connection: &ConnectionId) -> Result<(), DatabaseError> {
        self.call(Call::Disconnect { connection: connection.clone() })
    }
    async fn list_schemas(&self, connection: &ConnectionId) -> Result<Vec<SchemaInfo>, DatabaseError> {
        self.call(Call::ListSchemas { connection: connection.clone() })
    }
    async fn list_tables(&self, connection: &ConnectionId, schema: &str) -> Result<Vec<TableInfo>, DatabaseError> {
        self.call(Call::ListTables { connection: connection.clone(), schema: schema.to_owned() })
    }
    async fn list_views(&self, connection: &ConnectionId, schema: &str) -> Result<Vec<TableInfo>, DatabaseError> {
        self.call(Call::ListViews { connection: connection.clone(), schema: schema.to_owned() })
    }
    async fn describe_table(&self, connection: &ConnectionId, schema: &str, table: &str) -> Result<TableDescription, DatabaseError> {
        self.call(Call::DescribeTable { connection: connection.clone(), schema: schema.to_owned(), table: table.to_owned() })
    }
    async fn execute_query(&self, connection: &ConnectionId, request: QueryRequest) -> Result<QueryResult, DatabaseError> {
        self.call(Call::ExecuteQuery { connection: connection.clone(), request })
    }
    async fn cancel_query(&self, connection: &ConnectionId, query: &QueryId) -> Result<(), DatabaseError> {
        self.call(Call::CancelQuery { connection: connection.clone(), query: query.clone() })
    }
    async fn check(&self) -> Result<String, DatabaseError> {
        self.call(Call::Check)
    }
    async fn describe_details(&self, connection: &ConnectionId, schema: &str, table: &str) -> Result<TableDetails, DatabaseError> {
        self.call(Call::DescribeDetails { connection: connection.clone(), schema: schema.to_owned(), table: table.to_owned() })
    }
    async fn object_ddl(&self, connection: &ConnectionId, schema: &str, name: &str) -> Result<String, DatabaseError> {
        self.call(Call::ObjectDdl { connection: connection.clone(), schema: schema.to_owned(), name: name.to_owned() })
    }
    async fn set_auto_commit(&self, connection: &ConnectionId, on: bool) -> Result<(), DatabaseError> {
        self.call(Call::SetAutoCommit { connection: connection.clone(), on })
    }
    async fn commit(&self, connection: &ConnectionId) -> Result<(), DatabaseError> {
        self.call(Call::Commit { connection: connection.clone() })
    }
    async fn rollback(&self, connection: &ConnectionId) -> Result<(), DatabaseError> {
        self.call(Call::Rollback { connection: connection.clone() })
    }
    async fn list_objects(&self, connection: &ConnectionId, schema: &str) -> Result<Vec<SchemaObject>, DatabaseError> {
        self.call(Call::ListObjects { connection: connection.clone(), schema: schema.to_owned() })
    }
    async fn export_ddl(&self, connection: &ConnectionId, schema: &str, kind: &str, name: &str) -> Result<ExportedDdl, DatabaseError> {
        self.call(Call::ExportDdl {
            connection: connection.clone(),
            schema: schema.to_owned(),
            kind: kind.to_owned(),
            name: name.to_owned(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{pipe, BufReader};
    use std::sync::Condvar;
    use std::time::Duration;

    /// Answers schemas, and holds a query until it is cancelled.
    #[derive(Default)]
    struct Fake {
        cancelled: (Mutex<bool>, Condvar),
    }

    #[async_trait]
    impl DatabaseDriver for Fake {
        fn kind(&self) -> DatabaseKind {
            DatabaseKind::Oracle
        }
        async fn connect(&self, _: ConnectionConfig, secret: Option<Secret>) -> Result<ConnectionSummary, DatabaseError> {
            match secret.as_ref().map(Secret::expose) {
                Some("pw") => Ok(ConnectionSummary { id: ConnectionId("c1".into()), kind: DatabaseKind::Oracle, server_version: None }),
                _ => Err(DatabaseError::AuthenticationFailed),
            }
        }
        async fn test_connection(&self, c: ConnectionConfig, s: Option<Secret>) -> Result<ConnectionSummary, DatabaseError> {
            self.connect(c, s).await
        }
        async fn disconnect(&self, _: &ConnectionId) -> Result<(), DatabaseError> {
            Ok(())
        }
        async fn list_schemas(&self, _: &ConnectionId) -> Result<Vec<SchemaInfo>, DatabaseError> {
            Ok(vec![SchemaInfo { name: "HR".into() }])
        }
        async fn list_tables(&self, _: &ConnectionId, _: &str) -> Result<Vec<TableInfo>, DatabaseError> {
            Ok(vec![])
        }
        async fn list_views(&self, _: &ConnectionId, _: &str) -> Result<Vec<TableInfo>, DatabaseError> {
            Ok(vec![])
        }
        async fn describe_table(&self, _: &ConnectionId, _: &str, _: &str) -> Result<TableDescription, DatabaseError> {
            Err(DatabaseError::Internal { message: "no".into() })
        }
        async fn execute_query(&self, _: &ConnectionId, _: QueryRequest) -> Result<QueryResult, DatabaseError> {
            let (lock, wake) = &self.cancelled;
            let guard = wake.wait_timeout_while(lock.lock().unwrap(), Duration::from_secs(5), |c| !*c).unwrap();
            if *guard.0 { Err(DatabaseError::Cancelled { query: QueryId("q".into()) }) } else { Err(internal("never cancelled")) }
        }
        async fn cancel_query(&self, _: &ConnectionId, _: &QueryId) -> Result<(), DatabaseError> {
            *self.cancelled.0.lock().unwrap() = true;
            self.cancelled.1.notify_all();
            Ok(())
        }
        async fn check(&self) -> Result<String, DatabaseError> {
            Ok("client 19.8".into())
        }
    }

    /// A RemoteDriver whose "process" is `serve_io` on a thread, over pipes.
    fn remote() -> RemoteDriver {
        RemoteDriver::new(DatabaseKind::Oracle, || {
            let (to_driver_read, to_driver_write) = pipe()?;
            let (from_driver_read, from_driver_write) = pipe()?;
            thread::spawn(move || serve_io(Arc::new(Fake::default()), "9.9.9", BufReader::new(to_driver_read), from_driver_write));
            Ok(Link::new(BufReader::new(from_driver_read), to_driver_write, None))
        })
    }

    #[test]
    fn calls_errors_and_secrets_cross_the_process_boundary() {
        let driver = remote();
        assert_eq!(driver.hello().unwrap().driver_version, "9.9.9");
        let config = ConnectionConfig::Sqlite { path: "x".into(), read_only: true };
        assert_eq!(block_on(driver.connect(config.clone(), Some(Secret::new("pw")))).unwrap().id.0, "c1");
        assert_eq!(block_on(driver.connect(config, Some(Secret::new("bad")))), Err(DatabaseError::AuthenticationFailed));
        assert_eq!(block_on(driver.list_schemas(&ConnectionId("c1".into()))).unwrap()[0].name, "HR");
        assert_eq!(block_on(driver.check()).unwrap(), "client 19.8");
    }

    #[test]
    fn a_cancel_reaches_a_running_query() {
        let driver = Arc::new(remote());
        driver.hello().unwrap();
        let running = {
            let driver = driver.clone();
            thread::spawn(move || {
                let request = QueryRequest { query_id: QueryId("q".into()), sql: "select".into(), max_rows: 1, allow_mutation: false };
                block_on(driver.execute_query(&ConnectionId("c1".into()), request))
            })
        };
        thread::sleep(Duration::from_millis(100));
        block_on(driver.cancel_query(&ConnectionId("c1".into()), &QueryId("q".into()))).unwrap();
        assert_eq!(running.join().unwrap(), Err(DatabaseError::Cancelled { query: QueryId("q".into()) }));
    }

    #[test]
    fn api_versions_match_by_major_or_zero_minor() {
        assert!(api_compatible("0.1.0", "0.1.7"));
        assert!(!api_compatible("0.1.0", "0.2.0"));
        assert!(api_compatible("1.2.0", "1.9.0"));
        assert!(!api_compatible("1.2.0", "2.0.0"));
    }
}
