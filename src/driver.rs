use async_trait::async_trait;

use crate::{
    ConnectionConfig, ConnectionId, ConnectionSummary, DatabaseError, DatabaseKind, ExportedDdl,
    QueryId, QueryRequest, QueryResult, SchemaInfo, SchemaObject, Secret, TableDescription,
    TableDetails, TableInfo,
};

fn unsupported(kind: DatabaseKind, op: &str) -> DatabaseError {
    DatabaseError::Unsupported { kind, operation: op.into() }
}

/// Object-safe interface every Docklet database driver implements.
#[async_trait]
pub trait DatabaseDriver: Send + Sync {
    fn kind(&self) -> DatabaseKind;
    async fn connect(&self, config: ConnectionConfig, secret: Option<Secret>) -> Result<ConnectionSummary, DatabaseError>;
    async fn test_connection(&self, config: ConnectionConfig, secret: Option<Secret>) -> Result<ConnectionSummary, DatabaseError>;
    async fn disconnect(&self, connection: &ConnectionId) -> Result<(), DatabaseError>;
    async fn list_schemas(&self, connection: &ConnectionId) -> Result<Vec<SchemaInfo>, DatabaseError>;
    async fn list_tables(&self, connection: &ConnectionId, schema: &str) -> Result<Vec<TableInfo>, DatabaseError>;
    async fn list_views(&self, connection: &ConnectionId, schema: &str) -> Result<Vec<TableInfo>, DatabaseError>;
    async fn describe_table(&self, connection: &ConnectionId, schema: &str, table: &str) -> Result<TableDescription, DatabaseError>;
    async fn execute_query(&self, connection: &ConnectionId, request: QueryRequest) -> Result<QueryResult, DatabaseError>;
    async fn cancel_query(&self, connection: &ConnectionId, query: &QueryId) -> Result<(), DatabaseError>;

    async fn describe_details(&self, _c: &ConnectionId, _s: &str, _t: &str) -> Result<TableDetails, DatabaseError> {
        Err(unsupported(self.kind(), "describe_details"))
    }
    async fn object_ddl(&self, _c: &ConnectionId, _s: &str, _n: &str) -> Result<String, DatabaseError> {
        Err(unsupported(self.kind(), "object_ddl"))
    }
    async fn list_objects(&self, _c: &ConnectionId, _s: &str) -> Result<Vec<SchemaObject>, DatabaseError> {
        Err(unsupported(self.kind(), "list_objects"))
    }
    async fn export_ddl(&self, _c: &ConnectionId, _s: &str, _k: &str, _n: &str) -> Result<ExportedDdl, DatabaseError> {
        Err(unsupported(self.kind(), "export_ddl"))
    }
    async fn set_auto_commit(&self, _c: &ConnectionId, _on: bool) -> Result<(), DatabaseError> {
        Err(unsupported(self.kind(), "set_auto_commit"))
    }
    async fn commit(&self, _c: &ConnectionId) -> Result<(), DatabaseError> {
        Err(unsupported(self.kind(), "commit"))
    }
    async fn rollback(&self, _c: &ConnectionId) -> Result<(), DatabaseError> {
        Err(unsupported(self.kind(), "rollback"))
    }
    async fn check(&self) -> Result<String, DatabaseError> {
        Ok(String::new())
    }
}
