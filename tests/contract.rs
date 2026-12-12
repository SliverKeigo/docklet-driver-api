use std::path::PathBuf;

use docklet_driver_api::{
    ConnectionConfig, ConnectionId, DatabaseError, DatabaseKind, QueryId, QueryRequest, Secret,
    Value,
};

#[test]
fn secret_never_prints_its_value() {
    let secret = Secret::new("hunter2");
    assert_eq!(format!("{secret:?}"), "Secret(***)");
    assert_eq!(secret.expose(), "hunter2");
}

#[test]
fn connection_config_serializes_without_password_and_with_kind_tag() {
    let config = ConnectionConfig::Postgres {
        host: "db.local".into(),
        port: 5432,
        database: "app".into(),
        user: "dev".into(),
        ssl_mode: None,
    };
    let json = serde_json::to_value(&config).unwrap();
    assert_eq!(
        json,
        serde_json::json!({
            "kind": "postgres", "host": "db.local", "port": 5432,
            "database": "app", "user": "dev"
        })
    );
    assert_eq!(config.kind(), DatabaseKind::Postgres);

    let back: ConnectionConfig = serde_json::from_value(json).unwrap();
    assert_eq!(back, config);
}

#[test]
fn sqlite_config_defaults_to_writable() {
    let config: ConnectionConfig =
        serde_json::from_str(r#"{"kind":"sqlite","path":"/tmp/a.db"}"#).unwrap();
    assert_eq!(
        config,
        ConnectionConfig::Sqlite {
            path: PathBuf::from("/tmp/a.db"),
            read_only: false
        }
    );
}

#[test]
fn query_request_disallows_mutation_unless_set() {
    let request: QueryRequest =
        serde_json::from_str(r#"{"queryId":"q1","sql":"select 1","maxRows":100}"#).unwrap();
    assert_eq!(request.query_id, QueryId("q1".into()));
    assert!(!request.allow_mutation);
}

#[test]
fn values_and_errors_have_stable_json_shapes() {
    assert_eq!(
        serde_json::to_value(Value::Int(7)).unwrap(),
        serde_json::json!({"type": "int", "value": 7})
    );
    assert_eq!(
        serde_json::to_value(Value::Null).unwrap(),
        serde_json::json!({"type": "null"})
    );

    let error = DatabaseError::UnknownConnection {
        connection: ConnectionId("c1".into()),
    };
    assert_eq!(
        serde_json::to_value(&error).unwrap(),
        serde_json::json!({"code": "unknownConnection", "connection": "c1"})
    );
    assert_eq!(error.to_string(), "unknown connection c1");
    let unsupported = DatabaseError::Unsupported {
        kind: DatabaseKind::Oracle,
        operation: "connect".into(),
    };
    assert_eq!(
        serde_json::to_value(&unsupported).unwrap(),
        serde_json::json!({"code": "unsupported", "kind": "oracle", "operation": "connect"})
    );
}

#[test]
fn oracle_config_defaults_to_service_name_and_accepts_sid() {
    let old: ConnectionConfig = serde_json::from_str(
        r#"{"kind":"oracle","host":"h","port":1521,"serviceName":"S","user":"u"}"#,
    )
    .unwrap();
    assert!(matches!(
        old,
        ConnectionConfig::Oracle {
            connect_by: docklet_driver_api::OracleConnectBy::ServiceName,
            ..
        }
    ));
    let sid: ConnectionConfig = serde_json::from_str(
        r#"{"kind":"oracle","host":"h","port":1521,"serviceName":"orcl","connectBy":"sid","user":"u"}"#,
    )
    .unwrap();
    assert!(matches!(
        sid,
        ConnectionConfig::Oracle {
            connect_by: docklet_driver_api::OracleConnectBy::Sid,
            ..
        }
    ));
}

#[test]
fn mssql_config_roundtrips_with_kind_tag() {
    let config = ConnectionConfig::Mssql {
        host: "sql.local".into(),
        port: 1433,
        database: "master".into(),
        user: "sa".into(),
        ssl_mode: Some(docklet_driver_api::SslMode::Prefer),
    };
    let json = serde_json::to_value(&config).unwrap();
    assert_eq!(
        json,
        serde_json::json!({
            "kind": "mssql", "host": "sql.local", "port": 1433,
            "database": "master", "user": "sa", "sslMode": "prefer"
        })
    );
    assert_eq!(config.kind(), DatabaseKind::Mssql);
    let back: ConnectionConfig = serde_json::from_value(json).unwrap();
    assert_eq!(back, config);
}
