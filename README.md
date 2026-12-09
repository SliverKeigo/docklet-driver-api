# docklet-driver-api

The shared contract between Docklet and its database drivers: the `DatabaseDriver`
trait, the DTOs (`ConnectionConfig`, `QueryRequest`, `QueryResult`, ...), `DatabaseError`
and `Secret`.

- No dependency on Native Shell, any UI, or any database client library.
- `ConnectionConfig` holds no password; secrets travel as `Secret`, which cannot be
  serialized and prints as `Secret(***)`.
- DTOs serialize as camelCase JSON with stable tags (`kind`, `code`, `type`), the shape
  the app's native bridge hands to TSX.

## Versioning

`0.1.x`. Adding fields or variants: minor bump. Removing or changing them: major bump
(while `0.x`, the minor number acts as major). Drivers must not depend on unreleased API.

```sh
cargo check
cargo test
```

## License

MIT
