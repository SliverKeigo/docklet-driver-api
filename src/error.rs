use serde::{Deserialize, Serialize};

use crate::{ConnectionId, DatabaseKind, QueryId};

/// Errors every driver reports in the same shape.
/// Messages must never contain passwords or full connection strings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
#[serde(tag = "code", rename_all = "camelCase")]
pub enum DatabaseError {
    #[error("{kind:?} driver does not support {operation}")]
    Unsupported { kind: DatabaseKind, operation: String },
    #[error("invalid connection config: {message}")]
    InvalidConfig { message: String },
    #[error("connection failed: {message}")]
    ConnectionFailed { message: String },
    #[error("authentication failed")]
    AuthenticationFailed,
    #[error("unknown connection {}", connection.0)]
    UnknownConnection { connection: ConnectionId },
    #[error("unknown query {}", query.0)]
    UnknownQuery { query: QueryId },
    #[error("query failed: {message}")]
    Query {
        message: String,
        /// Database-specific error code (SQLSTATE, ORA-xxxxx, ...), when known.
        #[serde(default, rename = "sqlState", alias = "sql_state")]
        sql_state: Option<String>,
    },
    #[error("statement requires confirmation before it can modify data or schema")]
    MutationNotConfirmed,
    #[error("query {} was cancelled", query.0)]
    Cancelled { query: QueryId },
    #[error("internal driver error: {message}")]
    Internal { message: String },
}
