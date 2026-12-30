# Architecture

## Two applications

```mermaid
flowchart LR
    browser([Browser])
    front["frontend<br/>Topcoat"]
    back["backend<br/>Axum"]
    kc[Keycloak]
    redis[("Redis<br/>sessions")]
    pg[(PostgreSQL)]
    files[("Garage bucket<br/>or uploads folder")]

    browser -- "__Host-RUST_AXUM_APP_SESSION cookie" --> front
    front -- "pages call the API; /api, /uploads passed on" --> back
    back -- "sign-in, refresh, token keys, realm roles, account API" --> kc
    back --> redis
    back --> pg
    back -- "signs links, checks objects" --> files
    browser -- "signed PUT and GET" --> files
```

| Application                                     | What it is                                                                 |
|-------------------------------------------------|----------------------------------------------------------------------------|
| `frontend` ([front-end](../frontend/README.md)) | server-rendered pages on Topcoat, and a proxy to the back-end's API        |
| `backend` ([back-end](../backend/README.md))    | an Axum API over PostgreSQL and Redis, built as the modular monolith below |

The browser talks only to the front-end. It renders each page on the server, calling the back-end's API with the
browser's session cookie, and passes `/api/*`, without the prefix, and `/uploads/*` on to the back-end, so the
back-end's cookies are set on the front-end's address and every call is same-origin. The front-end holds no token and no
session of its own.

## A modular monolith with hexagonal modules

The back-end is one binary made of four modules, each split into the same three layers:

| Module                                                          | Holds                                                                         |
|-----------------------------------------------------------------|-------------------------------------------------------------------------------|
| [`identity`](../backend/src/identity/README.md)                 | sign-in, sessions, token verification and the accounts mirrored from Keycloak |
| [`keycloak_account`](../backend/src/keycloak_account/README.md) | the second factor and the language kept on the person's Keycloak account      |
| [`files`](../backend/src/files/README.md)                       | uploads in a bucket or on the local disk, with their metadata in PostgreSQL   |
| [`translations`](../backend/src/translations/README.md)         | the message catalog, its defaults and the admin overrides                     |

| Layer            | Holds                                                                        |
|------------------|------------------------------------------------------------------------------|
| `domain`         | entities, value types, errors and the repository traits; no I/O              |
| `application`    | the service and its use cases, and the ports: traits for everything outside  |
| `infrastructure` | the adapters: HTTP routes, Toasty persistence, Keycloak, Redis, S3, the disk |

Dependencies point inwards: `infrastructure` implements the ports of `application`, which uses `domain`. Each
module's `application/testing` holds in-memory fakes of its ports, so a use case is tested without a database or
Keycloak.

Between modules, one uses another only through what that module publishes, and only in one direction. A module that
others use publishes its `contracts`, the words of its domain any layer may use, and `identity` also publishes its
`guards`, the extractors other modules' HTTP adapters take. `files` and `translations` declare their permissions in
`identity::contracts` and guard their routes with `identity::guards`, `keycloak_account` takes the caller's token from
`identity::guards` and the languages from `translations::contracts`, and `identity` imports none of them.

What every module shares sits in two modules of its own: `shared_kernel` holds plain value types a domain may use, such
as a page request or the messages a module ships, with no I/O; `shared_http` holds what the HTTP adapters share, the
RFC 9457 problem documents and the paging parameters and responses.

These rules are checked on every change by the [architecture tests](../architecture/README.md), which read the source:
a module reached past what it publishes, a guard taken by a domain or an application, a domain that imports an adapter
or a cycle between modules fails the build.

## The composition root

`backend/src/bootstrap` is the only place that names a concrete adapter. A service is generic over its ports, and
`bootstrap` fixes them with type aliases (`AppIdentityService`, `AppKeycloakAccountService`, `AppFilesService`,
`AppTranslationsService`), so wiring is resolved at compile time with no container and no trait objects. Adding a port
to `identity` is one associated type in `IdentityPorts`.

`bootstrap` also decides which routers sit behind the auth guard; a module only provides its routes.

## Routes

The routes are declared in each module's `infrastructure/http/routes`, and `bootstrap::router` nests each module's
router under its path and decides which sit behind the auth guard.

The API is described by OpenAPI from the `#[utoipa::path]` on each handler. A route is added with `routes!`, which takes
its path from there, so none is left out of the description; the application does not serve it. The test
`every_route_is_described` writes the description to `target/openapi/openapi.json`, and CI lints it with Spectral by
the rules in `config/spectral/ruleset.yaml`, most of which follow the Zalando guidelines. By hand, after the tests, in
`backend`:

```bash
npx --yes @stoplight/spectral-cli@6.17.1 lint target/openapi/openapi.json --ruleset config/spectral/ruleset.yaml --fail-severity warn
```

A handler states what it needs through its extractor: `Auth` for a signed-in caller, `Permitted<P>` for a caller whose
roles grant the permission `P`. Each module declares the permissions it checks: [Authorization](authorization.md).

## The endpoints keep to one shape

- The paths stand at the root, without a version or an `/api` prefix; the front-end adds and removes the prefix, which
  tells the API apart from its pages.
- Fields and parameters are in `snake_case`, and the constants of an enumeration in `UPPER_SNAKE_CASE`.
- A field the API does not know is refused with `400` rather than passed over (`#[serde(deny_unknown_fields)]` on
  every request), so a misspelled name is found at once.
- An identifier is a string in JSON, whatever the database keeps; a path whose identifier is none answers `404`.
- `PUT` takes a whole resource; `PATCH /files/{id}` takes only the fields that change.
- What a request does to a resource is a resource of its own, a noun: `PUT /files/{id}/confirmation`,
  `PUT /files/{id}/soft-deletion`, `POST /admin/translations/imports`.
- A new role is named in `Location` by its whole address, which begins with `API_PUBLIC_URL`, never with the `Host` of
  the request.

## Collections are paged

`GET /files`, `/users`, `/admin/roles` and `/admin/translations` take `limit`, how many entries to give, 1 to 100 and 20
by default; a limit out of range is a validation problem. They answer one page and the whole addresses of the
pages one can go to:

```json
{
  "items": [{ "id": "7", "original_name": "report.pdf" }],
  "total": 57,
  "self": "https://app.example/api/files?limit=20",
  "first": "https://app.example/api/files?limit=20",
  "next": "https://app.example/api/files?limit=20&cursor=GkS5…",
  "last": "https://app.example/api/files?limit=20&cursor=9aTf…"
}
```

`total`, how many entries the whole list has, is there only for a request with `Prefer: return=total-count` (RFC
7240), as counting reads the whole list; the front end asks for it. The answer with it says
`Preference-Applied: return=total-count`, and every answer names `Prefer` in `Vary`, so no cache gives one for the
other. `prev` is left out on the first page and `next` on the last. The addresses begin with
`API_PUBLIC_URL` and keep the filters. A page starts from the cursor in them, which names an entry, rather than from a
number of entries to skip, so nothing repeats and nothing is left out while others change the list. The cursor is
encrypted with `CURSOR_KEY` and bound to the path and the filters: with others it is a `400`. `PagedList` in
`shared_http` reads it and writes the links, and `PageRequest::read` in `shared_kernel` reads the page.

Files and accounts, which grow with use, are paged by the database, by their identifiers, with a count; the newest files
come first, accounts in the order they were mirrored. Roles and messages, bounded by the code and the configuration, are
paged in memory, and `/admin/translations` also takes `q`, which keeps the messages whose key or text, in either
language, holds it, and `status`, `MISSING`, `OUTDATED` or `OVERRIDDEN`, which keeps those that are so in one of the
languages. A message comes with its `translations`, one for each language: the `text` shown, the `default_text`, whether
it is `customized`, and the `overridden_default` of an outdated one. `PageRequest` and `PageResult` are in
`shared_kernel`, `PageQuery` and `PageResponse` in `shared_http`.

## Errors are message keys

Every refusal is an RFC 9457 problem document carrying a message key instead of a sentence: [Error
responses](mechanisms/error-responses.md).

## Database

PostgreSQL through the Toasty ORM. Each module keeps its persistence records in `infrastructure/persistence/records`,
separate from the domain types, and converts between the two in its repository.
