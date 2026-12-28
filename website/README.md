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
- `index.md`, `features.md`, `download.md` and the same files in `it/`: title and description of each page, used by search engines.

## The features page

- Texts: `.vitepress/content/features/`, one file per language. Give a feature `since` when it is not in a release yet: the page marks it "In the next version" and drops the mark by itself once that version is out.
- Pictures and films: `.vitepress/theme/images/features/`, always the editor in English and the light theme, on `examples/feature-tour`. A still is `<name>-900.webp` and `<name>-1800.webp` (1800 × 1092); a film is `<name>.mp4` (H.264, no sound) with `<name>-1800.webp` as its poster.
- Comparison: `compare.ts` holds the answers, by kind of tool and never by name. They come from public documentation read in December 2026. Write `unknown` when you find nothing about a feature, never `no`. When you check them again, update the date in the note of every language.

## The download page

`.vitepress/releases.ts` reads every release from the GitHub API during the build, so the page needs no request in the visitor's browser. If the API does not answer, the build stops and the site online stays as it is. Set `GITHUB_TOKEN` if you build often: without it GitHub allows 60 requests an hour.

## Publishing

`.github/workflows/website.yml` builds the site and publishes it on GitHub Pages when `website/` changes on `main`, and again when a release is published, edited or removed. A pull request only builds it.

It needs, once, from an admin of the repository: Settings > Pages > Source set to **GitHub Actions**, and the custom domain `getcoursecraft.org`.

## Add a language

1. Add it to `LOCALES` in `.vitepress/site.ts`.
2. Copy `.vitepress/content/en.ts` to a file for the language, translate it, and list it in `.vitepress/content/index.ts`.
3. Do the same in `.vitepress/content/features/`. Add `<language>/index.md`, `<language>/features.md` and `<language>/download.md` with a translated title and description.

The language links, `hreflang` and the sitemap follow from these.

## Texts

Don't name other companies' products: write "other authoring tools". Say only what the app does today.
