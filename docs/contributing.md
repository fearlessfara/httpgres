# Contributing

## Development setup

- Rust stable **1.88+** (`rust-toolchain.toml`)
- PostgreSQL 14+ (local or `docker compose up postgres`)
- Node 22+ for TypeScript / Neon / Drizzle tests
- Python 3.10+ for the Python driver and SQLAlchemy tests

```bash
# Format + lint
cargo fmt --all
cargo clippy -p httpgres -p httpgres-pool -p httpgres-protocol -p httpgres-bridge -p httpgres-client -- -D warnings

# Tests (expects Postgres + init.sql roles)
cargo test -p httpgres-protocol
cargo test -p httpgres --lib
cargo test -p httpgres-client -- --test-threads=1
cargo test -p httpgres-integration -- --test-threads=1
```

Driver / ORM commands are listed in the root `README.md`.

## Repository layout

See the monorepo map in the root README and ADRs under `docs/adr/`. Prefer extending existing crates over adding new ones.

## Pull requests

1. Branch from `main`.
2. Keep changes focused; update docs when behaviour or config changes.
3. Do **not** publish to crates.io, npm, PyPI, Docker Hub, or GHCR from a PR.
4. Ensure CI (`.github/workflows/ci.yml`) is green.
5. For distribution/workflow changes, keep publish steps gated (`push: false` defaults).

## Documentation

User-facing ops docs live in `docs/`. Keep them concise and avoid marketing copy. Update the compatibility matrices when verification status changes:

- [orm-compatibility.md](orm-compatibility.md)
- [http-vs-websocket.md](http-vs-websocket.md)
- [limitations.md](limitations.md)

## Licence

Contributions are accepted under the Apache License 2.0 (`LICENSE`).
