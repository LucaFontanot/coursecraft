# `.story` schema catalog

This folder maps every element and attribute the format uses. It is the base for the
documented field catalog, the Rust model and parser, and the per-structure import
transformers (see the plan in [../knowledge-roadmap.md](../knowledge-roadmap.md)).

| File | What it is |
|---|---|
| [census.md](census.md) | Generated census, one section per element: where it appears, its parents and children, and each attribute with its value kinds, numeric range and, for enum-like fields, its values and the parameters each value uses |
| `census.json` | The same census, machine-readable, for tools and checks |

## Regenerating

```sh
cargo xtask story-schema /path/to/samples            # writes census.md and census.json here
cargo xtask story-schema /path/to/samples -o out/ --min-files 3   # list only values seen in 3+ projects
```

The tool (`coursecraft_story::census`) reads every `.story` under the folder, every XML part in
each package and every escaped XML document inside text and attribute fields (up to three levels
deep), with the importer's package and XML limits. Rerun it when the sample set grows and commit
both files together.

## What the census records

- **Elements**, keyed by local name: how often and in how many projects, which document roots
  hold them (`story`, `sld`, `layout`, `master`, `Document`, …), parents and children. An
  escaped document's root lists its host as `element#xml` (or `element@attr#xml`).
- **Value kinds** per field: `empty`, `bool`, `int`, `float`, `unset` (the format's "not set"
  sentinels), `guid`, `color`, `duration`, `token`, `base64`, `path`, `xml`, `text`. Numbers also
  get their range.
- **Values** of enum-like fields: fields with at most 48 distinct short tokens. A field with more
  is `open`.
- **"With"**: for each listed value, what its occurrences carry clearly more often than the
  element overall: its own attributes that hold a value (`@a`), its children (`<c>`) and its
  children's attributes that hold a value (`<c>@a`). This is how fields whose meaning depends on
  another field's value show up. For example, a trigger's action kind names the child attribute
  that holds its target.

## Privacy rules (built into the tool)

The output is committed, the samples are not, so the tool never writes part names, file names,
text content or media, and prints values only when all of these hold:

1. the value is a short token without spaces (no free text, paths, GUIDs, colours or base64);
2. the field's name does not suggest it holds names, titles, text, values typed by an author,
   paths, addresses or credentials (`name`, `title`, `text`, `value`, `str…`, `path`, `url`,
   `user`, `pass…`, `server`, `key`, `secret`, `token`, `auth`, `account`, `tenant`, …). An
   element's own text counts as a field named after the element, in both outputs;
3. the value was seen in at least `--min-files` projects (default 1: everything seen once is
   catalogued). The only exception is an
   enum-shaped field, where the common values already cover 90 % of uses: its rarer values are
   listed too, with their project count, but only when they look like format vocabulary (a
   number, a boolean, or an identifier of at most 32 characters made of letters first, then
   letters, digits, `_` or `-`).

Review the diff for anything that looks like content before committing a regenerated census.

After regenerating, run `cargo xtask story-catalog` so the [catalog](../catalog/README.md) gains rows
for new elements, attributes and values, then `cargo xtask story-model` so the typed model gains
their structs, fields and enum variants.
