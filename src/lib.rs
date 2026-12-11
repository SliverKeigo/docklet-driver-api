//! Shared contract between Docklet and its database drivers.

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
    ColumnInfo, ConnectionConfig, ConnectionId, ConnectionSummary, ConstraintInfo, ConstraintKind,
    DatabaseKind, ExportedDdl, ForeignKeyTarget, IndexColumn, IndexInfo, ObjectKind,
    OracleConnectBy, QueryColumn, QueryId, QueryRequest, QueryResult, QueryRow, ReferencingKey,
    SchemaInfo, SchemaObject, SslMode, TableDescription, TableDetails, TableInfo, TableStats,
    TriggerInfo, Value,
};
pub use secret::Secret;

pub const API_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Parses a strict `major.minor[.patch]` version (rejecting garbage segments).
fn parse_semver(v: &str) -> Option<(u64, u64)> {
    let mut it = v.trim().strip_prefix('v').unwrap_or(v.trim()).split('.');
    let major = it.next()?.parse::<u64>().ok()?;
    let minor = it.next()?.parse::<u64>().ok()?;
    if let Some(patch) = it.next() {
        let patch_core = patch.split(['-', '+']).next().unwrap_or("");
        patch_core.parse::<u64>().ok()?;
    }
    if it.next().is_some() {
        return None;
    }
    Some((major, minor))
}

/// Whether a driver built against `driver` works with an app built against `app`:
/// identical major version, and while major is 0, identical minor version.
pub fn api_compatible(app: &str, driver: &str) -> bool {
    match (parse_semver(app), parse_semver(driver)) {
        (Some((0, ma)), Some((0, md))) => ma == md,
        (Some((a, _)), Some((d, _))) => a == d,
        _ => false,
    }
}
