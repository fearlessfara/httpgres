# Distribution (prepared, not published)

Spec §19 requires packaging pipelines for GHCR, Docker Hub, crates.io, npm, PyPI, and GitHub Releases. **Nothing is published externally until explicitly authorised.**

## Current version

`0.1.0` across Cargo workspace, `@httpgres/client`, and Python `httpgres`.

## Containers

| Target | Workflow | Default behaviour |
|--------|----------|-------------------|
| GHCR `ghcr.io/<owner>/httpgres` | `.github/workflows/docker.yml` | PR/main: amd64 smoke build, **no push**. `workflow_dispatch` multi-arch; `push` input defaults **false**. |
| Docker Hub | — | Documented only; enable a second `images:` entry when credentials exist and publishing is authorised. |

Multi-arch platforms: `linux/amd64`, `linux/arm64`.

OCI labels are set in the `Dockerfile` (`org.opencontainers.image.*`).

## GitHub Releases

`.github/workflows/release.yml` on `v*` tags (or manual dispatch):

- Builds Linux amd64 + arm64 binaries, checksums
- Generates an SPDX SBOM (Syft)
- Runs **dry-run** packaging (`cargo package`, `npm pack`, `python -m build`)
- Opens a **draft** GitHub Release (no registry uploads)

## Language packages

| Package | Manifest | Publish gate |
|---------|----------|--------------|
| `httpgres` (server binary crate) | `crates/httpgres/Cargo.toml` | `publish = false` until authorised |
| `httpgres-client` | `crates/client/Cargo.toml` | `publish = false` |
| `httpgres-protocol` / `pool` / `bridge` | respective Cargo.toml | `publish = false` (internal or future) |
| `@httpgres/client` | `drivers/typescript/package.json` | `"private": false` + `publishConfig`; do not `npm publish` yet |
| `httpgres` (Python) | `drivers/python/pyproject.toml` | metadata complete; do not `twine upload` yet |
| `@httpgres/drizzle` | `integrations/drizzle/package.json` | same policy |

### Operator checklist (when authorised)

1. Confirm licence headers and CHANGELOG / release notes.
2. Tag `vX.Y.Z` matching manifests.
3. Allow release workflow draft; verify artifacts.
4. Flip docker workflow `push=true` (GHCR) and optionally add Docker Hub login.
5. `cargo publish -p httpgres-client` (and others as decided) after `cargo package` review.
6. `npm publish` from `drivers/typescript` after `npm pack` review.
7. `twine upload` from `drivers/python` after `python -m build` review.

## Security scanning

`.github/workflows/security.yml` runs `cargo audit`, `npm audit`, and Trivy (filesystem + image). Findings should be triaged before any first public release.

## Semantic versioning

Pre-1.0: breaking changes allowed with release notes. Prefer lockstep version bumps across server + official drivers for the first public cut.
