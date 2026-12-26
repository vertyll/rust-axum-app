# Translation catalog

Where the text behind every message key comes from, and how an administrator's edits survive a deployment.

The defaults ship inside the binary, as ICU MessageFormat, from the files of their owners:

| Owner         | Files                                                                                                                                                             |
|---------------|-------------------------------------------------------------------------------------------------------------------------------------------------------------------|
| each module   | `src/<module>/messages/pl.json` and `en.json`: the errors it answers with                                                                                         |
| `shared_http` | `src/shared_http/messages`: the errors every module shares                                                                                                        |
| the front-end | `translations/<area>/pl.json` and `en.json`: the texts of one area of its pages, such as `layout` (navigation, footer, error pages), `common`, `files` or `admin` |

Each module declares its files as a `Messages` constant, the type in `shared_kernel`, and the composition root collects
them, as it collects the modules' permissions; this module knows none of them. No key is
shipped by two owners; the application does not start otherwise. At startup the stored catalog is
brought in line with them: new keys are added, changed defaults adopted and keys the code no longer uses dropped.

Anyone whose role grants `TRANSLATIONS_EDIT` can override any message; listing them all needs `TRANSLATIONS_VIEW`. An
override survives a [new default](#outdated-overrides) until it is reset, and it is checked before it is stored: it must
parse as ICU MessageFormat and may use only [the parameters of its defaults](#parameters), so a typo cannot break a
message at runtime.

A plural must have every form its language has, `one`, `few`, `many` and `other` in Polish, `one` and `other` in
English, and no other, so a missing `many` or a misspelled `fwe` is refused; `other` alone is enough where the wording
does not depend on the number. The same rules hold for the shipped defaults, and an application with a broken one does
not start.

## One language is enough

The contract between the code and an administrator:

- the code owns the keys, and ships each with a text in at least one of the supported languages;
- a locked text must be there in every supported language, as nobody could fill in a missing one;
- an administrator gives the texts of the other supported languages, and may reword any that is not locked;
- a key or a language is added only in the code, never through the page or an import.

A key needs a text in one language only, and the application starts without the other. A new text is a new key in one
of the files. The catalog leaves the text out for a reader of the other language, who sees the key itself, such as
`common.save`, until an administrator fills it in on the translations page, which marks it and can list only the
missing ones (`?status=missing`). It is never taken from the other language: that would look finished, while a key shows
what is missing. A key with no text in any language is a mistake, and the application does not start.

Each language is on its own: a text filled in or changed in Polish does not stop the English one from following its
default at the next deployment. Each is also saved and given back its default on its own, with `PUT` and `DELETE` on
`/admin/translations/{key}/{language}`.

## Outdated overrides

An override keeps the default it was written against. When the code ships another one, the override still wins, but it
is outdated: it may say what is no longer true, such as "Delete the account" where the application now deactivates it.
The page of a message shows the old default and the new one, and the administrator decides:

- to keep the override, by saving the same text again, which is then written against the new default;
- to take the new default, by giving the override up.

An override equal to its default is none, so a new default that says the same as the override ends it. A text filled in
where the language had no default is outdated once the code ships one. `GET /admin/translations` answers with the
old default of each outdated text in `overridden_default`, and `?status=` lists only the messages with a text that is
`MISSING`, `OUTDATED` or `CUSTOMIZED`.

Overrides made before this was recorded count from the default they had at that moment, so they become outdated only
with the next change of it.

## Parameters

The code fills in the same parameters whatever the language, so those a text may use are those of the defaults of its
key, in all languages together. A text without a default of its own is therefore checked too.

| A text                          | Outcome                                                                                   |
|---------------------------------|-------------------------------------------------------------------------------------------|
| uses a parameter no default has | refused: nobody fills it in, and the reader would see `{limit}`                           |
| leaves a parameter out          | accepted: "Too short" is a correct sentence without `{min}`                               |
| is empty                        | refused with `translations.errors.empty_message`; an import leaves a missing text missing |

Whether a text without a parameter still says enough is for the person who writes it: no check can tell.

## Texts nobody edits

The terms of use, the privacy policy and the dates of both, the keys beginning with `legal.`, change only with the
code, since their wording goes through a review and a date of its own. The module refuses to override or reset them,
whatever the role, with `409` and `translations.errors.locked`; the list answers `locked`, so the page shows them with a
lock and opens them for reading only. A text locked after it was overridden goes back to its default at the next
startup. As nobody could fill one in, a test of the composition root fails when a locked text is missing in a language.

## Spreadsheet export and import

`GET /admin/translations/export` (`TRANSLATIONS_VIEW`) gives the whole catalog as an XLSX sheet, a row per key with
the columns `key, pl, en`, and `POST /admin/translations/imports` (`TRANSLATIONS_EDIT`) takes an edited copy back, in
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
does not exist, or one that is in the file twice. A text is checked by the rules above, and may not be longer than 2000
characters. A blank one is an error where the language has a default, and stands for a missing text where it has none,
so an administrator can also fill in the missing texts here. One left as the catalog has it is not checked, so an
exported file can always be imported, and one equal to its default removes the override. A key that is not in the file
keeps its texts.

The answer to an import that was taken counts the keys, `updated` and `unchanged`.

## Who reads it

Clients load one language from `GET /translations/{language}` and render every `code` of a problem document with
it. Adding an error to a module is therefore adding its key to the files of that module. The answer carries an `ETag`
and `Cache-Control: no-cache`, so a browser asks each time whether the texts have changed, and gets an empty `304` when
they have not.

The texts live in the back-end, not in the front-end that shows most of them, so an administrator corrects one without a
release. The price is that a new label needs the back-end that ships it before the front-end that uses it.

## The language of a request

The catalog's address names the language, and every other answer carries keys, so no answer depends on
`Accept-Language` and none needs `Vary`. The header is read where a person has not chosen a language yet: by the
front-end, for its first page, and by the sign-in, which passes it to Keycloak as `ui_locales`. The front-end sends the
language it shows in that same header, the one RFC 9110 has for it. Languages are named by the BCP 47 tags `pl` and
`en`, in the files, the address, `<html lang>` and Keycloak.
