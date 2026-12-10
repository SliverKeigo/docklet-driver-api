//! Shared contract between Docklet and its database drivers.
//!
//! Every driver crate (`docklet-ext-sqlite`, `docklet-ext-postgres`, ...) implements
//! [`DatabaseDriver`] against these DTOs. The crate knows nothing about Native Shell,
//! the UI, or any concrete database client library.

mod driver;
mod error;
mod model;
mod secret;
pub mod statement;
#[cfg(feature = "protocol")]
pub mod protocol;

pub use driver::DatabaseDriver;
pub use error::DatabaseError;
pub use model::{
    ColumnInfo, ConnectionConfig, ConstraintInfo, ConstraintKind, ForeignKeyTarget, IndexColumn, IndexInfo,
    ReferencingKey, TableDetails, TableStats, TriggerInfo, ConnectionId, ConnectionSummary, DatabaseKind, ObjectKind,
    OracleConnectBy, QueryColumn, QueryId, QueryRequest, QueryResult, QueryRow, SchemaInfo, SslMode,
    TableDescription, TableInfo, Value, SchemaObject, ExportedDdl,
};
pub use secret::Secret;

/// Version of this contract. Drivers report the version they were built against so
/// the app can refuse a driver compiled for an incompatible major version.
pub const API_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Whether a driver built against `driver` works with an app built against
/// `app`: the same major version, and while it is 0, the same minor one.
pub fn api_compatible(app: &str, driver: &str) -> bool {
    let parts = |v: &str| v.split('.').map(|p| p.parse::<u64>().ok()).take(2).collect::<Vec<_>>();
    let (a, d) = (parts(app), parts(driver));
    match (a.first(), d.first()) {
        (Some(Some(0)), Some(Some(0))) => a.get(1) == d.get(1) && a.get(1).is_some_and(|m| m.is_some()),
        (Some(Some(x)), Some(Some(y))) => x == y,
        _ => false,
    }
}
