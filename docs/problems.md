# Problems

The kinds of problem the API answers with. The `type` of a problem document (RFC 9457) is the address of its section
here, its `title` is the heading, and its `code` is the key of the text a client shows: [Error
responses](mechanisms/error-responses.md).

A refusal that says no more than its status, such as a path that leads nowhere or a missing permission, has no
section: its type is `about:blank`, and the status says it all.

An address here is part of the API: a heading is never changed once released.

## Auth cross site request

**Status 403**, code `auth.errors.cross_site_request`. The browser says the request comes from another site. Send it
from a page of the application.

## Auth csrf token invalid

**Status 403**, code `auth.errors.csrf_token_invalid`. The request changes something, came with a session cookie and
lacks the token that proves its page sent it. Send the value of the cookie `XSRF-TOKEN` in the header `X-XSRF-TOKEN`.

## Auth identity provider unavailable

**Status 503**, code `auth.errors.identity_provider_unavailable`. Keycloak cannot be reached. Send the same request
later.

## Auth invalid token

**Status 401**, code `auth.errors.invalid_token`. The access token is malformed, expired or meant for another
application. Get a new one from Keycloak.

## Auth session expired

**Status 401**, code `auth.errors.session_expired`. The session cannot be prolonged any more. Sign in again.

## Auth sign in rejected

**Status 401**, code `auth.errors.sign_in_rejected`. Keycloak refused to finish the sign-in, for example because it
was started too long ago. Start the sign-in again.

## Auth user not found

**Status 404**, code `auth.errors.user_not_found`. There is no such user, or there is none any more. Read the list of
users again and use an identifier from there.

## Files invalid link

**Status 403**, code `files.errors.invalid_link`. The link to the file has expired, or its signature is wrong. Ask for
a new link.

## Files not found

**Status 404**, code `files.errors.not_found`. There is no such file, or there is none any more. Read the list of
files again and use an identifier from there.

## Files not pending

**Status 409**, code `files.errors.not_pending`. The upload was confirmed before. Nothing is left to do.

## Files not uploaded

**Status 409**, code `files.errors.not_uploaded`. The storage has no file of the announced size. Upload the file
again.

## Keycloak account unavailable

**Status 503**, code `keycloak_account.errors.unavailable`. The account service of Keycloak cannot be reached. Send
the same request later.

## Roles already exists

**Status 409**, code `roles.errors.already_exists`. A role has this name. Choose another name.

## Roles last unrestricted holder

**Status 409**, code `roles.errors.last_unrestricted_holder`. This is the last person with every permission, without
whom nobody could manage the others. Give such a role to another person first.

## Roles last unrestricted role

**Status 409**, code `roles.errors.last_unrestricted_role`. This is the last role with every permission, without which
nobody could manage the others. Give every permission to another role first.

## Roles not found

**Status 404**, code `roles.errors.not_found`. There is no such role, or there is none any more. Read the list of
roles again and use an identifier from there.

## Roles still assigned

**Status 409**, code `roles.errors.still_assigned`. People still have the role. Take it from them first.

## Roles system role

**Status 409**, code `roles.errors.system_role`. The roles `admin` and `user` belong to the application. They cannot
be removed.

## Roles unrestricted role

**Status 409**, code `roles.errors.unrestricted_role`. A role with every permission is not removed at once. Limit its
permissions first.

## Translations import invalid file

**Status 400**, code `translations.errors.import_invalid_file`. The file cannot be read as an XLSX workbook. Export
the texts, change them in that file and send it.

## Translations import invalid header

**Status 400**, code `translations.errors.import_invalid_header`. The first row of the sheet does not name the columns
in `expected` of the arguments. Keep the first row of the export as it is.

## Translations import rejected

**Status 400**, code `translations.errors.import_rejected`. The spreadsheet has errors, listed row by row, and nothing
was imported. Correct the rows and send the file again.

## Translations locked

**Status 409**, code `translations.errors.locked`. The text is one that cannot be changed. Leave it as it is.

## Translations not found

**Status 404**, code `translations.errors.not_found`. There is no such text in the catalog, or there is none any more.
Read the catalog again and use an identifier from there.

## Translations unknown language

**Status 404**, code `translations.errors.unknown_language`. The application is not translated into this language. Use
one of the languages the API lists.

## Validation

**Status 400**, code `errors.validation`. Fields of the request are not valid; `errors` names each with the keys of
its texts, and `args` holds their arguments by field. Correct those fields and send the request again.
