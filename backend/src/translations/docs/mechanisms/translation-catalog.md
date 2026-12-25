# Translation catalog

Where the text behind every message key comes from, and how an administrator's edits survive a deployment.

The defaults ship inside the binary, as ICU MessageFormat, from the files of their owners:

| Owner         | Files                                                                                                                                                             |
|---------------|-------------------------------------------------------------------------------------------------------------------------------------------------------------------|
| each module   | `src/<module>/messages/pl.json` and `en.json`: the errors it answers with                                                                                         |
| `shared_http` | `src/shared_http/messages`: the errors every module shares                                                                                                        |
| the front-end | `translations/<area>/pl.json` and `en.json`: the texts of one area of its pages, such as `layout` (navigation, footer, error pages), `common`, `files` or `admin` |

Each module declares its files as a `Messages` constant, the type in `shared_kernel`, and the composition root collects
them, as it collects the modules' permissions; this module knows none of them. Both languages of an owner list the same
keys, and no key is shipped by two owners; the application does not start otherwise. At startup the stored catalog is
brought in line with them: new keys are added, changed defaults adopted and keys the code no longer uses dropped.

Anyone whose role grants `TRANSLATIONS_EDIT` can override any message; listing them all needs `TRANSLATIONS_VIEW`. An
override survives a new default until it is reset, and it is checked before it is stored: it must parse as ICU
MessageFormat and may use only the placeholders of its default, so a typo cannot break a message at runtime.

A plural must have every form its language has, `one`, `few`, `many` and `other` in Polish, `one` and `other` in
English, and no other, so a missing `many` or a misspelled `fwe` is refused; `other` alone is enough where the wording
does not depend on the number. The same rules hold for the shipped defaults, and an application with a broken one does
not start.

## Texts nobody edits

The terms of use, the privacy policy and the dates of both, the keys beginning with `legal.`, change only with the
code, since their wording goes through a review and a date of its own. The module refuses to override or reset them,
whatever the role, with `409` and `translations.errors.locked`; the list answers `locked`, so the page shows them with a
lock and opens them for reading only. A text locked after it was overridden goes back to its default at the next
startup.

## Spreadsheet export and import

`GET /api/admin/translations/export` (`TRANSLATIONS_VIEW`) gives the whole catalog as an XLSX sheet, a row per key with
the columns `key, pl, en`, and `POST /api/admin/translations/import` (`TRANSLATIONS_EDIT`) takes an edited copy back, in
the field `file` of a multipart form.

The import takes all of the file or nothing. Every row is checked first, and when anything is wrong the answer is `400`
with `translations.errors.import_rejected`, whose `args` list every error at once, so the file is corrected once:

```json
{
  "count": 1,
  "rejections": [
    { "row": 57, "key": "common.save", "language": "pl", "code": "translations.errors.import_empty_message", "args": {} }
  ]
}
```

`row` is the number the spreadsheet shows, and `language` is `null` when the error concerns the whole row: a key that
does not exist, or one that is in the file twice. A text is checked by the rules above, and may not be blank or longer
than 2000 characters. One left as the catalog has it is not checked, so an exported file can always be imported, and one
equal to its default removes the override. A key that is not in the file keeps its texts.

The answer to an import that was taken counts the keys, `updated` and `unchanged`.

## Who reads it

Clients load one language from `GET /api/translations/{language}` and render every `code` of a problem document with
it. Adding an error to a module is therefore adding its key to both files of that module.
