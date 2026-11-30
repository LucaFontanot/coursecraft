# `.story` typed model

`coursecraft_story::model` is a typed Rust view of every element the [census](schema/README.md)
found. It is the layer between the XML and the import transformers: it knows the format's
structure and value types, and nothing about `course.json`.

Status: **built and used.** The importer reads every part through the model, with one transformer
per structure ([importer.md](importer.md#code-layout)).

## How it is made

`cargo xtask story-model` generates `crates/story/src/model/generated/` from two sources:

| Source | Gives |
|---|---|
| `schema/census.json` | Every element, its attributes, the value kinds of each attribute, the listed values of token fields, parents and children |
| [catalog/](catalog/README.md) | The module each element lives in (its catalog page), and the doc comment of every struct, field and enum variant: Meaning, Mark and Status |

A field nobody has studied yet shows `❓ Not studied yet.` in its doc comment, just as its
catalog row has no Meaning and the ❓ mark. `cargo xtask ci` runs `story-model --check`, which
fails when the generated files differ from what the census and catalog give, so a catalog edit
needs a regeneration in the same commit.

The hand-written part is `crates/story/src/model/mod.rs`: the `Element` trait, the value types,
the declaring macros, the `Item` child type, and the package reader.

## What it looks like

| `.story` | Rust |
|---|---|
| Element `sceneLst` | struct `SceneLst` in module `project`; `Story`, `Sld`, `Data`, … likewise |
| Attribute `playG` | field `play_g: Option<Guid>` |
| Token attribute with at least two listed values (`data@action`) | enum `DataAction { JumpToSlide, AdjustVar, …, Unlisted(String) }` |
| Children | `children: Vec<Item>`, in document order; `first::<T>()` and `all::<T>()` pick a type |
| Element text | `text()` |
| Escaped document in a text field | stays a `String`; `model::parse_document` reads it into the model |
| Every XML part of a package | `model::Package::read`, with `story()` and `roots::<T>()` |
| An attribute of an element whose type the caller does not know | `Item::attr(name)`; `Item::child`, `children`, `elements`, `text` read by name; `Item::first::<T>()` types a child |

Attribute types come from the value kinds the census saw:

| Kinds seen | Type | Reads |
|---|---|---|
| `bool` | `Flag` | `get()`: `true`/`True`/`1`, `false`/`False`/`0` |
| `int`, `float`, `unset` | `Num` | `get()` with the "not set" sentinels as `None`; `ms()` |
| `guid` | `Guid` | `get()`: empty and the nil GUID are `None` |

Each type's `read(&str)` reads text found by name the same way, so code reading by name and code
reading typed fields agree.
| `duration` | `Duration` | `ms()` from ISO 8601 |
| `color` | `Color` | raw text |
| token with listed values | generated enum | variant per value, `Unlisted` for the rest |
| anything else (text, paths, mixed kinds) | `String` | as written |

Names: element names become PascalCase and attribute names snake_case. A Rust keyword gets a
trailing `_` (`type_`). Two element names that differ only in the case of their first letter
both make the same name, so the one that starts upper-case gets `Upper` appended
(`AiCaptions` and `AiCaptionsUpper`). An element whose name is one of the model's own type
names gets `El` appended (`DefaultEl`).

## Lossless

Every value type keeps the attribute text as written, so writing back never reformats a number
or a boolean. An attribute the census never saw on that element, a repeated attribute, and the
namespace declarations go to `other_attrs`. An element the census never saw is an
`Item::Unknown` holding its name and attributes as read, with its children typed like any
other element's, so name-based reading (`child`, `items`, `first`) reaches them; this is how
objects seen in too few samples to be typed (such as the snipped rectangles) still import.
Text nodes, whitespace included, stay `Item::Node`. Two things are not
kept: attribute order and namespace prefixes, since elements are read by local name.

`cargo xtask story-model --verify <folder>` reads every XML part of every sample into the
model, writes it back and compares the trees, attribute order aside. It prints counts and format
vocabulary only (element and attribute names), never file names, part names or content. On the
current sample set it reads and writes back all 2 053 parts unchanged, with no untyped attribute
and no unknown element.

## Limits

- One struct per element name: the census merges an element name used in different places (a
  trigger action's `audio` parameters and the media library's `audio` entries), and so does the
  model. Fields seen in only one of those places are `None` in the other.
- Children are not typed per parent: any element may appear in any `children`. The struct's doc
  comment lists the parents and children the census saw.
- Escaped documents are not parsed while reading; the field holds the text until a caller
  parses it.
