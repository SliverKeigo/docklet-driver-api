use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DatabaseKind { Sqlite, Postgres, Mysql, Oracle, Mssql }

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ConnectionId(pub String);

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct QueryId(pub String);

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SslMode { #[default] Disable, Prefer, Require }

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum OracleConnectBy { #[default] ServiceName, Sid }

/// Where and how to connect. Holds no password: secrets travel separately as [`crate::Secret`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ConnectionConfig {
    #[serde(rename_all = "camelCase")]
    Sqlite {
        path: PathBuf,
        #[serde(default, alias = "read_only")]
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
        service_name: String,
        #[serde(default)]
        connect_by: OracleConnectBy,
        user: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ssl_mode: Option<SslMode>,
    },
    #[serde(rename_all = "camelCase")]
    Mssql {
        host: String,
        port: u16,
        database: String,
        user: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ssl_mode: Option<SslMode>,
    },
}

impl ConnectionConfig {
    pub fn kind(&self) -> DatabaseKind {
        match self {
            Self::Sqlite { .. } => DatabaseKind::Sqlite,
            Self::Postgres { .. } => DatabaseKind::Postgres,
            Self::Mysql { .. } => DatabaseKind::Mysql,
            Self::Oracle { .. } => DatabaseKind::Oracle,
            Self::Mssql { .. } => DatabaseKind::Mssql,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionSummary {
    pub id: ConnectionId,
    pub kind: DatabaseKind,
    pub server_version: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SchemaInfo { pub name: String }

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ObjectKind { Table, View }

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SchemaObject {
    pub kind: String,
    pub name: String,
    #[serde(default)]
    pub references: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ExportedDdl {
    pub ddl: String,
    #[serde(default)]
    pub foreign_keys: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TableInfo { pub schema: String, pub name: String, pub kind: ObjectKind }

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ColumnInfo {
    pub name: String,
    pub data_type: String,
    pub nullable: bool,
    pub primary_key: bool,
    pub default_value: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IndexColumn {
    pub name: String,
    pub descending: bool,
    #[serde(default)]
    pub expression: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IndexInfo {
    pub name: String,
    pub columns: Vec<IndexColumn>,
    pub unique: bool,
    pub index_type: String,
    pub status: String,
    pub constraint: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ConstraintKind { PrimaryKey, Unique, Check, ForeignKey }

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ForeignKeyTarget {
    pub schema: String,
    pub table: String,
    pub columns: Vec<String>,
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
    pub generated_name: bool,
    pub condition: Option<String>,
    pub references: Option<ForeignKeyTarget>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReferencingKey {
    pub name: String,
    pub schema: String,
    pub table: String,
    pub columns: Vec<String>,
    pub referenced_columns: Vec<String>,
    pub on_delete: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TriggerInfo {
    pub name: String,
    pub timing: String,
    pub event: String,
    pub enabled: bool,
    pub source: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TableStats {
    pub num_rows: Option<i64>,
    pub size_bytes: Option<i64>,
    pub tablespace: Option<String>,
    pub partitioned: bool,
    pub temporary: bool,
    pub created: Option<String>,
    pub last_ddl: Option<String>,
    pub last_analyzed: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TableDetails {
    pub comment: Option<String>,
    pub indexes: Vec<IndexInfo>,
    pub constraints: Vec<ConstraintInfo>,
    pub referenced_by: Vec<ReferencingKey>,
    pub triggers: Vec<TriggerInfo>,
    pub stats: TableStats,
    pub view_query: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TableDescription { pub table: TableInfo, pub columns: Vec<ColumnInfo> }

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueryRequest {
    pub query_id: QueryId,
    pub sql: String,
    pub max_rows: u32,
    #[serde(default)]
    pub allow_mutation: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueryColumn { pub name: String, pub data_type: String }

/// A cell value, normalized across databases.
/// Non-finite floats (`NaN`, `±Infinity`) serialize as `Value::Text` so JSON IPC never breaks.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "type", content = "value", rename_all = "camelCase")]
pub enum Value {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    Text(String),
    Bytes(Vec<u8>),
}

impl Serialize for Value {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        #[serde(tag = "type", content = "value", rename_all = "camelCase")]
        enum Wire<'a> { Null, Bool(bool), Int(i64), Float(f64), Text(&'a str), Bytes(&'a [u8]) }
        match self {
            Self::Null => Wire::Null.serialize(s),
            Self::Bool(v) => Wire::Bool(*v).serialize(s),
            Self::Int(v) => Wire::Int(*v).serialize(s),
            Self::Float(v) if v.is_finite() => Wire::Float(*v).serialize(s),
            Self::Float(v) => Wire::Text(if v.is_nan() { "NaN" } else if v.is_sign_positive() { "Infinity" } else { "-Infinity" }).serialize(s),
            Self::Text(v) => Wire::Text(v).serialize(s),
            Self::Bytes(v) => Wire::Bytes(v).serialize(s),
        }
    }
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
    pub rows_affected: Option<u64>,
    pub truncated: bool,
    pub elapsed_ms: u64,
    #[serde(default)]
    pub in_transaction: bool,
}
