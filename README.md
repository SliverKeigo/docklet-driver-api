# docklet-driver-api

[Docklet](https://github.com/SliverKeigo/docklet-app) 数据库驱动的接口定义、DTO 模型、SQL 读写安全分类器与进程通信协议。

驱动作为独立可执行文件运行，通过 stdin / stdout 收发 JSON 行，协议实现见 `src/protocol.rs`。Rust 驱动启用 `protocol` feature 后调用 `protocol::serve` 即可接入；非 Rust 实现可参考 [docklet-ext-oracle](https://github.com/SliverKeigo/docklet-ext-oracle)。

## 核心能力

- **跨语言 IPC 协议**：基于 NDJSON 的请求 / 响应、连接生命周期管理与查询取消（`cancelQuery`），内建语义化协议版本兼容校验。
- **安全与健壮性保障**：`Secret` 密码类型在 `Debug` / 日志输出中自动脱敏；统一 SQL 语句读写分类器与事务控制识别；非有限浮点数（`NaN` / `±Inf`）安全序列化。
- **契约与属性测试**：提供协议、序列化与对抗性 SQL 分类属性测试套件（`tests/contract.rs`、`tests/property.rs`）。

## 官方数据库驱动

- Oracle：[docklet-ext-oracle](https://github.com/SliverKeigo/docklet-ext-oracle)（纯 Go `go-ora`，无需 Instant Client）
- SQL Server：[docklet-ext-mssql](https://github.com/SliverKeigo/docklet-ext-mssql)（纯 Go `go-mssqldb`，无需 ODBC / FreeTDS）
- PostgreSQL：[docklet-ext-postgres](https://github.com/SliverKeigo/docklet-ext-postgres)（纯 Rust，无需 `libpq`）
- MySQL / MariaDB：[docklet-ext-mysql](https://github.com/SliverKeigo/docklet-ext-mysql)（纯 Rust `rustls`，无需 `libmysqlclient`）
- SQLite：[docklet-ext-sqlite](https://github.com/SliverKeigo/docklet-ext-sqlite)（纯 Rust，内置 SQLite 3）

## 使用与测试

```toml
docklet-driver-api = { git = "https://github.com/SliverKeigo/docklet-driver-api", tag = "v0.1.5", features = ["protocol"] }
```

```sh
cargo test --all-features
```

## License

[MIT](./LICENSE)
