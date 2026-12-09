# docklet-driver-api

Docklet 和数据库驱动之间的接口：`DatabaseDriver` trait、数据结构（`ConnectionConfig`、`QueryRequest`、`QueryResult` 等）、`DatabaseError`，以及驱动进程的通信协议。

驱动是独立进程，Docklet 按需启动，通过 stdin/stdout 每行收发一个 JSON。所以驱动用什么语言写都行，比如 [docklet-ext-oracle](https://github.com/SliverKeigo/docklet-ext-oracle) 用的是 Go。

## 写一个驱动

用 Rust 的话，实现 `DatabaseDriver`，在 `main` 里调用 `protocol::serve`：

```toml
docklet-driver-api = { git = "https://github.com/SliverKeigo/docklet-driver-api", tag = "v0.1.0", features = ["protocol"] }
```

```rust
use std::sync::Arc;

fn main() -> std::io::Result<()> {
    docklet_driver_api::protocol::serve(Arc::new(MyDriver::new()), env!("CARGO_PKG_VERSION"))
}
```

其他语言照着 `src/protocol.rs` 实现即可。请求用 `op` 区分，响应带回同一个 `id`，成功放在 `ok`，失败放在 `error`：

```
→ {"id":1,"op":"hello"}
← {"id":1,"ok":{"kind":"oracle","apiVersion":"0.1.0","driverVersion":"0.1.3"}}
→ {"id":2,"op":"listSchemas","connection":"oracle-1"}
← {"id":2,"error":{"code":"unknownConnection","connection":"oracle-1"}}
```

每个请求要单独处理，不能排队，否则 `cancelQuery` 到不了正在跑的查询。

## 驱动包

一个目录，放 `manifest.json` 和可执行文件，Docklet 装到 `<数据目录>/drivers/<id>/`：

```json
{
  "id": "oracle",
  "kind": "oracle",
  "name": "Oracle",
  "description": "…",
  "version": "0.1.3",
  "apiVersion": "0.1.0",
  "executable": "docklet-driver-oracle",
  "settings": []
}
```

`executable` 在 Windows 上会自动补 `.exe`。`settings` 里的每一项（`key`、`label`、`env`、`type`、`hint`）会出现在 Docklet 的驱动设置里，用户填的值通过 `env` 指定的环境变量传给驱动进程。

## 版本

`apiVersion` 决定驱动能不能被加载：主版本相同才兼容，0.x 阶段要求次版本也相同。加字段或加变体升次版本，删除或改动升主版本（0.x 阶段升次版本）。

密码不放在 `ConnectionConfig` 里，单独以 `Secret` 传递。驱动的错误信息里不能出现密码或完整的连接串。

## 开发

```sh
cargo test --features protocol
```

## License

MIT
