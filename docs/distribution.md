# Distribution

Spec §19 packaging pipelines for GHCR, Docker Hub, crates.io, npm, PyPI, and GitHub Releases.

## Current version

`0.7.0` across Cargo workspace, `@httpgres/client`, `@httpgres/drizzle`, and Python `httpgres`.

Public cuts: `v0.4.0` (types), `v0.5.0` (security), `v0.6.0` / `v0.7.0` (performance).

## Containers

| Target | Workflow | Default behaviour |
|--------|----------|-------------------|
| GHCR `ghcr.io/<owner>/httpgres` | `.github/workflows/docker.yml` | PR/main: amd64 smoke for `runtime` + `debug` targets, **no push**. Publishing a GitHub Release pushes multi-arch with `release_version` (runtime tags + `-debug` suffix). |
| Docker Hub | — | Documented only; enable a second `images:` entry when credentials exist. |

Multi-arch platforms: `linux/amd64`, `linux/arm64`. Built natively (`ubuntu-latest` + `ubuntu-24.04-arm`); no QEMU.

Base images: builder `rust:1-trixie`, runtime `gcr.io/distroless/cc-debian13:nonroot`, debug `gcr.io/distroless/cc-debian13:debug-nonroot` (digests pinned in `Dockerfile`).

OCI labels are set in the `Dockerfile` (`org.opencontainers.image.*`).

## GitHub Releases

`.github/workflows/release.yml` on `v*` tags (or manual dispatch):

- Builds Linux amd64 + arm64 binaries natively (`ubuntu-latest` / `ubuntu-24.04-arm`; no cross-gcc), checksums
- Generates an SPDX SBOM (Syft)
- Runs packaging dry-runs (`cargo package`, `npm pack`, `python -m build`)
- Opens a **draft** GitHub Release

Publishing that draft (non-prerelease) triggers `.github/workflows/release-sdks.yml`.

## Language packages

| Package | Manifest | Publish |
|---------|----------|---------|
| `httpgres` (server binary crate) | `crates/httpgres/Cargo.toml` | `publish = false` (binary via GitHub Release / GHCR) |
| `httpgres-client` | `crates/client/Cargo.toml` | crates.io via release-sdks |
| `httpgres-protocol` / `pool` / `bridge` | respective Cargo.toml | unpublished (internal) |
| `@httpgres/client` | `drivers/typescript/package.json` | npm via release-sdks |
| `httpgres` (Python) | `drivers/python/pyproject.toml` | PyPI via release-sdks |
| `@httpgres/drizzle` | `integrations/drizzle/package.json` | npm via release-sdks |

### Operator checklist

1. Confirm licence headers and release notes.
2. Bump lockstep versions; tag `vX.Y.Z` on a commit that is an ancestor of `main` and whose manifests match the tag.
3. Allow `release` workflow draft; verify artifacts.
4. Publish the GitHub Release (not draft / not prerelease) → `release-sdks` publishes PyPI, crates.io, npm, and GHCR.
5. Triage security workflow findings before subsequent cuts.

## Security scanning

`.github/workflows/security.yml` runs `cargo audit`, `npm audit`, and Trivy (filesystem + image).

## Semantic versioning

Pre-1.0: breaking changes allowed with release notes. Prefer lockstep version bumps across server + official drivers.
