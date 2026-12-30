# Error responses

What the API answers when it refuses a request, and how a client turns that into text.

Every refusal is an RFC 9457 problem document (`application/problem+json`, built in
`shared_http/problem.rs`). The server never sends prose a person reads:

| Field    | Holds                                                                                                                 |
|----------|-----------------------------------------------------------------------------------------------------------------------|
| `type`   | the address of the problem's description in [Problems](../problems.md), or `about:blank` where the status says it all |
| `title`  | the heading of that description, or the status's reason phrase                                                        |
| `status` | the HTTP status                                                                                                       |
| `code`   | a key of the translation catalog, e.g. `roles.errors.not_found`                                                       |
| `args`   | the ICU arguments for that key; in a validation error, keyed by field                                                 |
| `errors` | in a validation error, the message keys of each invalid field                                                         |

There is no `detail`, as the text is the client's to render, and no `instance`, as `X-Flow-ID` names the request.

The client translates: it loads the catalog from `GET /translations/{language}` and formats `code` with `args` as
an ICU MessageFormat message, in its reader's language. A new error is therefore a new key in its module's
`i18n/en.json` and `pl.json`, never a sentence in the code. Each module maps its domain errors to
the values of an enum in `infrastructure/http/error.rs`, each with its status and its key. The enum is declared with
`problem_kinds!`, whose test fails until [Problems](../problems.md) describes the new one.

Two refusals come from the router rather than a module. A request to the API that takes longer than 25 seconds is
answered `503` with `errors.timeout`; the local disk's `/uploads` transfers have no such limit, as they last as long as
the file takes. A handler that panics is answered `500` with `errors.internal`, and what the panic said goes to the log
only.

## The id of a request

Every response, a refusal included, returns the id its request was followed by in `X-Flow-ID`, and every line logged for
the request has it, so whoever reports a fault can say which request it was. The id is the one the caller sent, if it is
1 to 128 letters, digits and `/`, `+`, `_`, `-` or `=`, and a new UUID otherwise. The front end takes or makes it
in `src/flow_id.rs` and sends it with every call to the back end, which does the same in `src/shared_http/flow_id.rs`,
so one id names a page and all the calls made for it. In both it is a field of the span of the request.
Each sweep of abandoned uploads, which no request began, has an id of its own.
