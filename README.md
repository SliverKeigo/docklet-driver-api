# docklet-driver-api

Docklet 数据库驱动的接口定义、DTO 模型和进程通信协议。

驱动作为独立可执行文件运行，通过 stdin/stdout 收发 JSON 行，协议见 `src/protocol.rs`。Rust 驱动启用 `protocol` feature 后调用 `protocol::serve` 即可；非 Rust 实现可参考 [docklet-ext-oracle](https://github.com/SliverKeigo/docklet-ext-oracle)。

## 官方驱动

- Oracle：[docklet-ext-oracle](https://github.com/SliverKeigo/docklet-ext-oracle)（纯 Go）
- PostgreSQL：[docklet-ext-postgres](https://github.com/SliverKeigo/docklet-ext-postgres)（纯 Rust）
- MySQL / MariaDB：[docklet-ext-mysql](https://github.com/SliverKeigo/docklet-ext-mysql)（纯 Rust）
- SQLite：[docklet-ext-sqlite](https://github.com/SliverKeigo/docklet-ext-sqlite)（内置 SQLite 3）

## 使用

```toml
docklet-driver-api = { git = "https://github.com/SliverKeigo/docklet-driver-api", tag = "v0.1.3", features = ["protocol"] }
```

```sh
cargo test --features protocol
```

## License

MIT
