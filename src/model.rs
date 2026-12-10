use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// Database engines Docklet knows about. A driver handles exactly one kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DatabaseKind {
    Sqlite,
    Postgres,
    Mysql,
    Oracle,
}

/// Opaque handle for an open connection, issued by the driver.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ConnectionId(pub String);

/// Opaque handle for a running query, chosen by the caller so it can cancel it.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct QueryId(pub String);

/// Transport encryption mode for network database connections.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SslMode {
    #[default]
    Disable,
    Prefer,
    Require,
}

/// Where and how to connect. Holds no password: secrets travel separately as
/// [`crate::Secret`] and are stored in the platform keychain.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ConnectionConfig {
    Sqlite {
        path: PathBuf,
        #[serde(default)]
        read_only: bool,
    },
    #[serde(rename_all = "camelCase")]
    Postgres {
        host: String,
        port: u16,
        database: String,
        user: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ssl_mode: Option<SslMode>,
    },
    #[serde(rename_all = "camelCase")]
    Mysql {
        host: String,
        port: u16,
        database: Option<String>,
        user: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ssl_mode: Option<SslMode>,
    },
    #[serde(rename_all = "camelCase")]
    Oracle {
        host: String,
        port: u16,
        /// The service name, or the SID when `connect_by` says so.
        service_name: String,
        #[serde(default)]
        connect_by: OracleConnectBy,
        user: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ssl_mode: Option<SslMode>,
    },
}

/// How an Oracle config names its database: by service name (Easy Connect,
/// the default) or by the older SID.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum OracleConnectBy {
    #[default]
    ServiceName,
    Sid,
}

impl ConnectionConfig {
    pub fn kind(&self) -> DatabaseKind {
        match self {
            Self::Sqlite { .. } => DatabaseKind::Sqlite,
            Self::Postgres { .. } => DatabaseKind::Postgres,
            Self::Mysql { .. } => DatabaseKind::Mysql,
            Self::Oracle { .. } => DatabaseKind::Oracle,
        }
    }
}

/// What the app shows for an open connection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionSummary {
    pub id: ConnectionId,
    pub kind: DatabaseKind,
    pub server_version: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SchemaInfo {
    pub name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ObjectKind {
    Table,
    View,
}

/// An object of a schema an export can write: a table, view, sequence,
/// stored code, trigger. `kind` is the database's own word (`TABLE`,
/// `PACKAGE`, ...).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SchemaObject {
    pub kind: String,
    pub name: String,
    /// Tables: the tables of the same schema its foreign keys point to.
    #[serde(default)]
    pub references: Vec<String>,
}

/// An object's DDL as an export writes it: statements ending in `;` (SQL) or
/// a line of `/` (PL/SQL). A table's foreign keys come apart, to run once
/// every table exists and holds its rows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ExportedDdl {
    pub ddl: String,
    #[serde(default)]
    pub foreign_keys: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TableInfo {
    pub schema: String,
    pub name: String,
    pub kind: ObjectKind,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ColumnInfo {
    pub name: String,
    /// The type as the database spells it (`varchar(255)`, `NUMBER(10,2)`, ...).
    pub data_type: String,
    pub nullable: bool,
    pub primary_key: bool,
    pub default_value: Option<String>,
    /// The column's comment (`COMMENT ON COLUMN`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
}

/// One key of an index: a column, or an expression (a function-based index).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IndexColumn {
    pub name: String,
    pub descending: bool,
    /// True when `name` is an expression, not a column.
    #[serde(default)]
    pub expression: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IndexInfo {
    pub name: String,
    pub columns: Vec<IndexColumn>,
    pub unique: bool,
    /// As the database names it: `NORMAL`, `BITMAP`, `FUNCTION-BASED NORMAL`, ...
    pub index_type: String,
    /// `VALID`, `UNUSABLE`, `N/A` (partitioned), ...
    pub status: String,
    /// The primary key or unique constraint the index enforces, if any.
    pub constraint: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ConstraintKind {
    PrimaryKey,
    Unique,
    Check,
    ForeignKey,
}

/// The key a foreign key points at.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ForeignKeyTarget {
    pub schema: String,
    pub table: String,
    pub columns: Vec<String>,
    /// `NO ACTION`, `CASCADE` or `SET NULL`.
    pub on_delete: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConstraintInfo {
    pub name: String,
    pub kind: ConstraintKind,
    pub columns: Vec<String>,
    pub enabled: bool,
    pub validated: bool,
    /// The database named it (`SYS_C0012345`).
    pub generated_name: bool,
    /// A check constraint's condition.
    pub condition: Option<String>,
    /// A foreign key's target.
    pub references: Option<ForeignKeyTarget>,
}

/// A foreign key of another table that points at this one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReferencingKey {
    pub name: String,
    pub schema: String,
    pub table: String,
    pub columns: Vec<String>,
    /// This table's columns it points at.
    pub referenced_columns: Vec<String>,
    pub on_delete: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TriggerInfo {
    pub name: String,
    /// `BEFORE EACH ROW`, `AFTER STATEMENT`, `INSTEAD OF`, ...
    pub timing: String,
    /// `INSERT OR UPDATE`, ...
    pub event: String,
    pub enabled: bool,
    /// Its whole definition, as a CREATE statement.
    pub source: String,
}

/// What the database keeps about a table besides its definition.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TableStats {
    /// Rows as of the last statistics gathering, not a count.
    pub num_rows: Option<i64>,
    pub size_bytes: Option<i64>,
    pub tablespace: Option<String>,
    pub partitioned: bool,
    pub temporary: bool,
    pub created: Option<String>,
    pub last_ddl: Option<String>,
    pub last_analyzed: Option<String>,
}

/// Everything about a table or view past its columns; drivers that cannot
/// tell part of it leave it empty.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TableDetails {
    pub comment: Option<String>,
    pub indexes: Vec<IndexInfo>,
    pub constraints: Vec<ConstraintInfo>,
    pub referenced_by: Vec<ReferencingKey>,
    pub triggers: Vec<TriggerInfo>,
    pub stats: TableStats,
    /// A view's query.
    pub view_query: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TableDescription {
    pub table: TableInfo,
    pub columns: Vec<ColumnInfo>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueryRequest {
    pub query_id: QueryId,
    pub sql: String,
    /// Upper bound on rows returned; drivers stop fetching past it and set
    /// [`QueryResult::truncated`].
    pub max_rows: u32,
    /// Must be true for statements that modify data or schema. The app sets it
    /// only after the user confirmed.
    #[serde(default)]
    pub allow_mutation: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueryColumn {
    pub name: String,
    pub data_type: String,
}

/// A cell value, normalized across databases.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "value", rename_all = "camelCase")]
pub enum Value {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    /// Text, and any type without a closer mapping (decimals, dates), as the
    /// database formats it.
    Text(String),
    Bytes(Vec<u8>),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct QueryRow(pub Vec<Value>);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueryResult {
    pub query_id: QueryId,
    pub columns: Vec<QueryColumn>,
    pub rows: Vec<QueryRow>,
    /// Rows changed by a mutation, when the database reports it.
    pub rows_affected: Option<u64>,
    /// True when more rows existed than `max_rows`.
    pub truncated: bool,
    pub elapsed_ms: u64,
    /// A transaction is open on the connection after this statement: its
    /// changes wait for [`commit`](crate::DatabaseDriver::commit) or
    /// [`rollback`](crate::DatabaseDriver::rollback). Drivers without
    /// transaction control leave it false.
    #[serde(default)]
    pub in_transaction: bool,
}
