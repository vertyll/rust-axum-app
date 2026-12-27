# Rust Axum App — front-end

A server-rendered web application on [Topcoat](https://github.com/tokio-rs/topcoat), in Rust. It holds no token and no
session of its own: the back-end signs people in and keeps their sessions ([Authentication](../docs/authentication.md)),
and every page calls the back-end's API with the browser's session cookie.

## Layout

The code is grouped by feature. A feature's module holds its pages, its form routes and, in `api.rs`, its calls to the
back-end; its URL is its module's path, so `app/files/file_id` serves `/files/{file_id}`.

| Path                             | Holds                                                                                                   |
|----------------------------------|---------------------------------------------------------------------------------------------------------|
| `src/app`                        | the layout, the home page, the security headers and every feature below                                 |
| `src/app/navigation`             | the top bar with the modules, the account, theme and language menus, and the side bar with the sections |
| `src/app/files`                  | the files: list, upload (`upload.js`), details, download, changes; `api.rs` calls `/files`              |
| `src/app/account`                | the reader's account, what their roles grant, password and second factor                                |
| `src/app/admin/users`            | the accounts and their roles; `api.rs` calls `/users` and `/admin/users`                                |
| `src/app/admin/roles`            | the roles and what each grants; `api.rs` calls `/admin/roles` and `/admin/permissions`                  |
| `src/app/admin/translations`     | the message catalog; `api.rs` calls `/admin/translations`                                               |
| `src/app/legal`                  | the terms of use and the privacy policy, written in the catalog                                         |
| `src/auth`                       | who is signed in and what their roles grant; `api.rs` calls `/users/me` and `/auth/logout`              |
| `src/i18n`                       | the reader's language and the catalog; `api.rs` calls `/translations/{language}`                        |
| `src/theme.rs`                   | the reader's color theme, from the cookie shared with Keycloak's pages, else the `theme` cookie         |
| `src/keycloak`                   | Keycloak's pages: the sign-in in the reader's theme and language, account actions, the second factor    |
| `src/keycloak_cookies.rs`        | the theme and language shared with Keycloak's pages, which the theme and the language read              |
| `src/backend`                    | what the features' calls share: the HTTP client, problem documents, and the proxy                       |
| `src/content_security_policy.rs` | the `Content-Security-Policy` of every response                                                         |
| `src/forms.rs`                   | how a form answers: `303 See Other` when accepted, the same page with the refusal when not              |
| `src/components`                 | the Topcoat UI components, installed with `topcoat ui add`, and the application's own                   |
| `styles.css`                     | the Tailwind input and the tokens, each a light and a dark color                                        |

`src/components` stays flat, as `topcoat ui` installs and updates its components there; a component one feature alone
uses lives in that feature's module.

## Navigation and tables

The top bar holds the modules (Start, Files, Administration), the account menu, the theme menu and the
language menu; the side bar on the left holds the sections of the open module, such as Translations, Roles and Users
under Administration, each shown only when the reader's roles grant it. On a phone the modules fold into a menu, and
the sections are listed under the bar. The menus are `<details>` elements, so they work without scripts.

A table (`data_table`) shows every column and scrolls sideways on a narrow screen, while its actions column stays at
the right edge (`row_actions`). Every list (files, users, roles, translations) is a shard paged by
`pagination`: the first, previous, next and last page, 5 to 100 items per page, the page and the total. Turning a
page, choosing a size or typing in the translations filter re-renders only the list, which asks the back-end for that
page ([Architecture: Collections are paged](../docs/architecture.md#collections-are-paged)).
The page is asked for by the cursor in the link to it. The size comes from the browser, so one not offered falls back to
the default, and a page whose entries are all gone shows the one before.

The pages are built from the components in `src/components`: those `topcoat ui` installed, and the application's own,
such as `icon` (a Heroicon by name), `dropdown`, `pagination`, `data_table`, `row_actions`,
`back_link`, `page_header`, `text_field`, `confirm` and `feedback`. The icons are Heroicons 2.2.0 (MIT),
kept in `components/icons.rs`.

## Theme

The theme menu offers System, Light and Dark, kept in the `theme` cookie and in the cookie shared with Keycloak's pages,
which is read first ([Authentication](../docs/authentication.md)), and written on `<html data-theme>`; a reader who
chose nothing gets System. Each token of `styles.css` holds a light and a dark color in `light-dark()`, and
`data-theme` sets the `color-scheme` that picks between them, so System follows the reader's system without a script,
and the page never flashes the other theme while it loads. Keycloak's pages wear the same colors
([Authentication: The sign-in pages](../docs/authentication.md#the-sign-in-pages)).

## Pages

| URL                                   | Shows                                                   | Needs                                      |
|---------------------------------------|---------------------------------------------------------|--------------------------------------------|
| `/`                                   | sign-in and sign-up for a guest, the sections otherwise | —                                          |
| `/account`                            | the profile, what the roles grant, password and 2FA     | a session                                  |
| `/files`, `/files/{id}`               | the files, an upload, a file's details                  | `FILES_VIEW`; `FILES_MANAGE` to change     |
| `/admin/users`, `/admin/users/{id}`   | the accounts and the roles each holds                   | `USERS_VIEW`; `USERS_MANAGE` to give roles |
| `/admin/roles`, `/admin/roles/{name}` | the roles and what each grants                          | `ROLES_VIEW`; `ROLES_MANAGE` to change     |
| `/admin/translations`, `.../{key}`    | the message catalog, filtered and paged by the back-end | `TRANSLATIONS_VIEW`; `TRANSLATIONS_EDIT`   |
| `/legal/terms`, `/legal/privacy`      | the terms of use and the privacy policy                 | —                                          |

Each page calls `require_auth` or `require_permission` itself, and hides what the reader's roles do not grant; the back
end checks every call again, so a hidden link is not the protection. A page that needs a session sends a signed-out
reader to sign in with `303`, and one the reader may not open answers `403` or `404` through the layout. Keycloak's
terms page links to the two legal pages.

## The back-end behind it

The browser talks only to this application. `/api/*` and `/uploads/*` are passed on to the back-end as the browser sent
them, without the prefix `/api`, which the back-end does not have, and the hop-by-hop headers, and refusing any `.` or
`..` segment, and redirects come back unfollowed. So the session cookie is set on this address, Keycloak returns to
`/api/auth/callback` here, and every call is same-origin. A file is uploaded by `src/app/files/upload.js`, which asks
`/api/files/upload-tickets` for a signed link, sends the bytes there with a progress bar, and confirms the upload,
sending the session's CSRF token from the `XSRF-TOKEN` cookie in `X-XSRF-TOKEN` with both calls to the API;
`/files/{id}/download` asks for a fresh download link at each click and redirects to it ([File
storage](../backend/src/files/docs/mechanisms/file-storage.md)). A link to a bucket leaves this address; a link to the
local disk is under `/uploads`, and what it returns is always sent as a download that cannot run as a page
(`Content-Disposition: attachment`, `nosniff`, a sandboxing `Content-Security-Policy`), so a script in it never acts
with the reader's session.

When a page calls the back-end itself, it sends only the session cookie and the `XSRF-TOKEN` cookie, adds the token in
`X-XSRF-TOKEN` to a change, and passes every `Set-Cookie` of the answer on to the browser, such as the cookie's renewed
expiry. These calls are made before the page renders, as cookies cannot
be written once the response has started.

## Changes and cross-site requests

A change is a form posted to a route here, never to the API. Topcoat's origin policy refuses a change sent from
another site before the route runs; the back-end sees the call from this server as same-origin, so that policy is the
check of where the change came from. The call to the back-end then carries the session's CSRF token, read from the
browser's `XSRF-TOKEN` cookie, which the back-end compares with the one it keeps in the session ([Cross-site
requests](../backend/src/identity/docs/mechanisms/cross-site-requests.md)); the forms need no hidden field.
Every response forbids being framed by another site (`X-Frame-Options: DENY`, `frame-ancestors 'none'`), so a page
cannot be laid under another site's clicks.

## Content-Security-Policy

Every response also carries the rest of a `Content-Security-Policy` (`src/content_security_policy.rs`), built once from
the configuration:

- scripts come only from this origin, as files; no inline script or event handler runs, so a component's script is an
  asset, as `components/dropdown.js` and `app/files/upload.js` are;
- `'unsafe-eval'` stays, as Topcoat's browser runtime compiles the expressions of its shards with `new Function`;
- styles come only from the stylesheet. The one `style` attribute allowed is the one `topcoat-icon` writes on every
  icon, by its hash (`'unsafe-hashes'`), since the crate cannot leave it out; a component styles itself by a class;
- the browser connects only to this origin and to the object storage it uploads to (`S3_PUBLIC_ENDPOINT`);
- no plugin, no other `<base>` and no form sent elsewhere.

Topcoat sets no nonce on the scripts it writes, so the policy allows this origin's scripts rather than a nonce and
`'strict-dynamic'`.

## Text

Every label and every error is a key of the back-end's catalog: `texts.t(key)`, `texts.t_with(key, args)`, and
`texts.problem(&problem)` for a refusal. The language is the one chosen in the header or on Keycloak's pages, kept in a
cookie both share, then the `lang` cookie, then the browser's `Accept-Language`, then Polish; the sign-in hands it to
Keycloak. A key missing from the reader's language is shown as the key itself and reported, never taken from another
language. Dates are shown in the reader's time zone, which they name: `time_zone.js` records the one the browser reports
in the `time_zone` cookie, and until it has, on the first page a browser loads or where scripts are off, they are shown
in UTC. `tests/catalog.rs` fails when a page uses a key the catalog has in neither language; one it has in one
language is filled in on the translations page.

## Running it

Start the infrastructure and the back-end first ([Development Setup](../docs/development-setup.md)). The Topcoat CLI
is built into `.tools/` once:

```bash
cargo install topcoat-cli --version 0.12.1 --locked --root .tools
```

Then:

```bash
.tools/bin/topcoat dev
```

The application is at `http://localhost:3000`, and rebuilds when a source file changes. The first build downloads the
pinned Tailwind CLI and checks it against the release's SHA-256; `build.rs` holds the version and the checksums.

Configuration comes from environment variables; `.env.example` lists them, and a `.env` next to it is read when present.

| Variable                  | Default                 | Purpose                                                                           |
|---------------------------|-------------------------|-----------------------------------------------------------------------------------|
| `HOST`, `PORT`            | `127.0.0.1`, `3000`     | where it listens                                                                  |
| `APP_ENVIRONMENT`         | none, required          | `local` or `production`, which also makes the cookies `Secure`                    |
| `BACKEND_INTERNAL_URL`    | `http://localhost:8080` | the back-end, as this server reaches it                                           |
| `BACKEND_TIMEOUT_SECONDS` | `30`                    | how long an API call may take, and a proxied transfer may stall                   |
| `S3_PUBLIC_ENDPOINT`      | `http://localhost:3900` | the object storage, as the browser reaches it to upload; required outside `local` |

`APP_ENVIRONMENT` also names the back-end's session cookie this server passes on: `__Host-RUST_AXUM_APP_SESSION` in
`production`, `RUST_AXUM_APP_SESSION` in `local`, as the back-end names it. `BACKEND_TIMEOUT_SECONDS` is at least 1.

## Checks

```bash
.tools/bin/topcoat fmt --rustfmt --check src tests build.rs
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
```

The formatter is given the sources by name: on its own it walks every folder, `target/` too, where the code generated
for the dependencies is not formatted.

The rules between its modules, such as components knowing no page, are checked by the [architecture
tests](../architecture/README.md).

## Production

The image builds the binary and its asset bundle together, as the bundle must come from the same build, and runs with
`APP_ENVIRONMENT=production`, which requires `BACKEND_INTERNAL_URL`. Its health check reads `/health`. The back-end's
`AUTH_CALLBACK_URL` and `AUTH_POST_LOGIN_URL` name this application's public address.
