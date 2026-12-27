# Rust Axum App — back-end

An Axum API over PostgreSQL and Redis, built as a modular monolith with hexagonal modules
([Architecture](../docs/architecture.md)). It signs users in and keeps their tokens
([Authentication](../docs/authentication.md)), decides what each role may do
([Authorization](../docs/authorization.md)) and answers errors as message keys
([Error responses](../docs/mechanisms/error-responses.md)).

## Layout

| Path                   | Holds                                                                                  |
|------------------------|----------------------------------------------------------------------------------------|
| `src/identity`         | sign-in, sessions, token verification, roles and the mirrored accounts                 |
| `src/keycloak_account` | the second factor and the language kept on the person's Keycloak account               |
| `src/files`            | uploads in a bucket or on the local disk, through signed links; metadata in PostgreSQL |
| `src/translations`     | the message catalog, its defaults and the admin overrides                              |
| `src/shared_kernel`    | the value types every module's domain may use, such as a page request                  |
| `src/shared_http`      | RFC 9457 problem documents, paging parameters and responses                            |
| `src/bootstrap`        | the composition root: configuration, adapters and the router                           |
| `src/bin/cli.rs`       | the `cli` binary, which drives the migrations                                          |
| `src/*/messages`       | the messages each module answers with, in Polish and English                           |
| `translations/<area>`  | the front-end's texts, one folder per area of its pages, such as `layout` or `files`   |
| `toasty`               | the migrations and the schema snapshots                                                |

## Modules

Each module is a hexagon of its own, with a README on its ports and adapters:

- [identity](src/identity/README.md) – Sign-in through Keycloak, sessions, token verification, roles and the mirrored
  accounts.
- [keycloak_account](src/keycloak_account/README.md) – The second factor and the language kept on the person's
  Keycloak account.
- [files](src/files/README.md) – Uploaded files: the bytes on a storage, the metadata in PostgreSQL.
- [translations](src/translations/README.md) – The message catalog every error key and label resolves against.

## Access

The composition root (`src/bootstrap`) puts every router but sign-in, the public catalog and `/health` behind the auth
layer, which reads the access token from the session or from `Authorization: Bearer`. A handler then names the
permission it needs with the `Permitted<P>` extractor; a caller whose roles do not grant it gets `403`. `/uploads`, the
local disk's signed links, is outside the auth layer: the signature in each link is its permission. Each module
declares its permissions and the stock roles that hold them ([Authorization](../docs/authorization.md)).

## Messages

Every error is a message key with its arguments, never a sentence. Each module ships its messages in
`src/<module>/messages`, and the front-end its texts in `translations/<area>`; at start-up they are merged into the
catalog, where an administrator may change any of them
([Translation catalog](src/translations/docs/mechanisms/translation-catalog.md)).

## Database

PostgreSQL through Toasty. In the `local` environment the schema is pushed at start-up; elsewhere the migrations in
`toasty/` are applied with `cargo run --bin cli -- migration apply`. Collections that grow, files and accounts, are
paged by the database ([Collections are paged](../docs/architecture.md#collections-are-paged)).

## Mechanisms

- [Token refresh](src/identity/docs/mechanisms/token-refresh.md) – How the session keeps a valid access token without
  signing the user out when requests race.
- [Cross-site requests](src/identity/docs/mechanisms/cross-site-requests.md) – Why a forged request from another site
  cannot act with the user's session, and the CSRF token that stops it.
- [File storage](src/files/docs/mechanisms/file-storage.md) – How a file's bytes reach a storage and come back, with
  signed links, and what happens on soft delete and delete.
- [Translation catalog](src/translations/docs/mechanisms/translation-catalog.md) – Where the text behind every message
  key comes from, and how an administrator's edits survive a deployment.
- [Error responses](../docs/mechanisms/error-responses.md) – The RFC 9457 problem document every refusal answers with.

## Running it

Start the infrastructure first ([Development Setup](../docs/development-setup.md)), then:

```bash
cargo run
```

`APP_ENVIRONMENT` has to be set: `cp .env.example .env` once, or `APP_ENVIRONMENT=local cargo run`. The `local`
environment points at the local containers; it listens on `http://localhost:8080`, which
only the front-end calls. Uploaded files go to the Garage bucket of the local containers, or to `uploads/` with
`FILES_STORAGE=local`.

## Checks

```bash
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
```

The Redis-backed tests start Redis with Testcontainers, so Docker or Podman must be running.

## API documentation

The shared modules publish their doc comments with rustdoc, behind a landing page that groups them by layer:

```bash
./rustdoc/build.sh
```

Output lands in `target/doc/`, with the index at `target/doc/index.html`; the `Rustdoc` workflow publishes it to GitHub
Pages from `main`. Doc comments with a broken link fail the build.

## Production

`APP_ENVIRONMENT=production` takes its settings from the environment and refuses to start while one of these is unset,
rather than fall back to a local value:

| Variable                                           | Purpose                                                               |
|----------------------------------------------------|-----------------------------------------------------------------------|
| `DB_HOST`, `DB_USERNAME`, `DB_PASSWORD`, `DB_NAME` | PostgreSQL                                                            |
| `REDIS_URL`                                        | the sessions and the shared token refreshes                           |
| `KEYCLOAK_REALM_URL`, `KEYCLOAK_CLIENT_SECRET`     | the realm and the confidential client                                 |
| `AUTH_CALLBACK_URL`, `AUTH_POST_LOGIN_URL`         | the front-end's public address, where sign-in returns                 |
| `FILES_SIGNING_KEY`                                | signs the local disk's links                                          |
| `CURSOR_KEY`                                       | seals the cursors of paged lists: `openssl rand -base64 32`           |
| `API_PUBLIC_URL`                                   | where clients reach the API, which the links between pages begin with |
| `S3_ENDPOINT`, `S3_BUCKET`                         | the bucket, with `FILES_STORAGE=s3`                                   |
| `S3_ACCESS_KEY`, `S3_SECRET_KEY`                   | its credentials, with `FILES_STORAGE=s3`                              |

Outside `local` the session cookie is `__Host-RUST_AXUM_APP_SESSION` and `Secure`, so the application must be served
over TLS; locally it is `RUST_AXUM_APP_SESSION` without `Secure`. `SESSION_INACTIVITY_TIMEOUT` (60 seconds to a week)
and `DB_MAX_CONNECTIONS` (at least 1) are checked at start-up.

`.env.example` lists every variable with its local default. Passwords, the client secret and the Redis URL are held as
secrets, which
are never printed, also not in a debug dump of the configuration. The image runs the binary on port `8080`, and its
health check reads `/health`.
