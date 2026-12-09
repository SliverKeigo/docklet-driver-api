use async_trait::async_trait;

use crate::{
    ConnectionConfig, ConnectionId, ConnectionSummary, DatabaseError, DatabaseKind, QueryId,
    QueryRequest, QueryResult, SchemaInfo, Secret, TableDescription, TableDetails, TableInfo,
};

/// The interface every Docklet database driver implements.
///
/// Object-safe (`Box<dyn DatabaseDriver>`) so the app's registry can hold drivers
/// of every kind and dispatch by [`DatabaseKind`]. Methods may block on I/O inside
/// their futures; the host is responsible for running them off the UI thread.
#[async_trait]
pub trait DatabaseDriver: Send + Sync {
    fn kind(&self) -> DatabaseKind;

    /// Opens a connection and keeps it until [`disconnect`](Self::disconnect).
    async fn connect(
        &self,
        config: ConnectionConfig,
        secret: Option<Secret>,
    ) -> Result<ConnectionSummary, DatabaseError>;

    /// Opens and closes a connection, reporting whether it worked.
    async fn test_connection(
        &self,
        config: ConnectionConfig,
        secret: Option<Secret>,
    ) -> Result<ConnectionSummary, DatabaseError>;

    async fn disconnect(&self, connection: &ConnectionId) -> Result<(), DatabaseError>;

    async fn list_schemas(
        &self,
        connection: &ConnectionId,
    ) -> Result<Vec<SchemaInfo>, DatabaseError>;

    async fn list_tables(
        &self,
        connection: &ConnectionId,
        schema: &str,
    ) -> Result<Vec<TableInfo>, DatabaseError>;

    async fn list_views(
        &self,
        connection: &ConnectionId,
        schema: &str,
    ) -> Result<Vec<TableInfo>, DatabaseError>;

    async fn describe_table(
        &self,
        connection: &ConnectionId,
        schema: &str,
        table: &str,
    ) -> Result<TableDescription, DatabaseError>;

    async fn execute_query(
        &self,
        connection: &ConnectionId,
        request: QueryRequest,
    ) -> Result<QueryResult, DatabaseError>;

    /// Asks a running query to stop; it then fails with [`DatabaseError::Cancelled`].
    async fn cancel_query(
        &self,
        connection: &ConnectionId,
        query: &QueryId,
    ) -> Result<(), DatabaseError>;

    /// Indexes, constraints, foreign keys both ways, triggers, comment and
    /// statistics of a table or view.
    async fn describe_details(
        &self,
        connection: &ConnectionId,
        schema: &str,
        table: &str,
    ) -> Result<TableDetails, DatabaseError> {
        let _ = (connection, schema, table);
        Err(DatabaseError::Unsupported { kind: self.kind(), operation: "describe_details".into() })
    }

    /// The database's own DDL of a table or view, with its indexes, comments
    /// and triggers, as statements ending in `;`.
    async fn object_ddl(
        &self,
        connection: &ConnectionId,
        schema: &str,
        name: &str,
    ) -> Result<String, DatabaseError> {
        let _ = (connection, schema, name);
        Err(DatabaseError::Unsupported { kind: self.kind(), operation: "object_ddl".into() })
    }

    /// Whether the driver can work on this machine (its client library found,
    /// ...), as one line for the settings page; an error says what is missing.
    async fn check(&self) -> Result<String, DatabaseError> {
        Ok(String::new())
    }
}
