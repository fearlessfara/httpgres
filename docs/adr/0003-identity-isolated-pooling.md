# ADR 0003 — Identity-isolated connection pooling

## Status

Accepted (milestone 1)

## Context

PostgreSQL username/password must remain the source of truth. Multiple databases and users must work without registering credentials in HTTPgres. A wrong password must never use a connection authenticated with a different password for the same username.

## Decision

Pool key = `(database, username, credential_identity)` where `credential_identity` is a Blake3 digest of the password (never logged).

- Credentials are validated against PostgreSQL before a new pool is inserted.
- Failed authentication does not create a durable pool entry.
- Maximum pool count and per-pool / global connection caps bound resource use.
- On release: always `ROLLBACK`. Use light recycle (keep prepared-statement cache) when the checkout did not dirty session state; otherwise `DISCARD ALL` then restore timeouts.
- Metrics label pools by opaque numeric `pool_id`, never by credential digest.

## Consequences

- Same user with rotated password gets a new pool automatically.
- Authentication latency on first use of a new identity includes a full Postgres login.
- Auth caching beyond “already authenticated pooled sessions” is not used; Postgres remains authoritative per connection.
