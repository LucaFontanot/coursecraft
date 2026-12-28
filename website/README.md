# CourseCraft website

The source of getcoursecraft.org: a static site built with [VitePress](https://vitepress.dev). It needs Node 20 or later and pnpm, and is not part of the Cargo workspace.

```sh
pnpm install
pnpm dev      # http://localhost:5180
pnpm build    # writes .vitepress/dist
```

## Where things are

- `.vitepress/content/`: the texts, one file per language. `en.ts` sets the shape; the others are checked against it by the editor.
- `.vitepress/theme/`: the landing page and its styles.
- `index.md`, `it/index.md`: title and description of each page, used by search engines.

## Add a language

1. Add it to `LOCALES` in `.vitepress/site.ts`.
2. Copy `.vitepress/content/en.ts` to a file for the language, translate it, and list it in `.vitepress/content/index.ts`.
3. Add `<language>/index.md` with a translated title and description.

The language links, `hreflang` and the sitemap follow from these.

## Texts

Don't name other companies' products: write "other authoring tools". Say only what the app does today.
