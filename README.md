# docklet-driver-api

Docklet 数据库驱动的接口定义和进程通信协议。

驱动是一个独立的可执行文件，通过 stdin/stdout 收发 JSON 行，协议见 `src/protocol.rs`。Rust 驱动启用 `protocol` feature 后调用 `protocol::serve` 即可，其他语言的实现可参考 [docklet-ext-oracle](https://github.com/SliverKeigo/docklet-ext-oracle)。

```toml
docklet-driver-api = { git = "https://github.com/SliverKeigo/docklet-driver-api", tag = "v0.1.0", features = ["protocol"] }
```

```sh
cargo test --features protocol
```

## License

MIT
