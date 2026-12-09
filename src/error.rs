use serde::{Deserialize, Serialize};

use crate::{ConnectionId, DatabaseKind, QueryId};

/// Errors every driver reports in the same shape.
///
/// Messages must never contain passwords or full connection strings; drivers
/// pass sanitized text only.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
#[serde(tag = "code", rename_all = "camelCase")]
pub enum DatabaseError {
    /// The driver does not implement this operation (yet, or for this database).
    #[error("{kind:?} driver does not support {operation}")]
    Unsupported {
        kind: DatabaseKind,
        operation: String,
    },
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
        sql_state: Option<String>,
    },
    /// The statement changes data or schema and the request did not allow it.
    #[error("statement requires confirmation before it can modify data or schema")]
    MutationNotConfirmed,
    #[error("query {} was cancelled", query.0)]
    Cancelled { query: QueryId },
    #[error("internal driver error: {message}")]
    Internal { message: String },
}
