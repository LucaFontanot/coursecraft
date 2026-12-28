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
- `index.md`, `download.md` and the same files in `it/`: title and description of each page, used by search engines.

## The download page

`.vitepress/releases.ts` reads every release from the GitHub API during the build, so the page needs no request in the visitor's browser. If the API does not answer, the build stops and the site online stays as it is. Set `GITHUB_TOKEN` if you build often: without it GitHub allows 60 requests an hour.

## Publishing

`.github/workflows/website.yml` builds the site and publishes it on GitHub Pages when `website/` changes on `main`, and again when a release is published, edited or removed. A pull request only builds it.

It needs, once, from an admin of the repository: Settings > Pages > Source set to **GitHub Actions**, and the custom domain `getcoursecraft.org`.

## Add a language

1. Add it to `LOCALES` in `.vitepress/site.ts`.
2. Copy `.vitepress/content/en.ts` to a file for the language, translate it, and list it in `.vitepress/content/index.ts`.
3. Add `<language>/index.md` and `<language>/download.md` with a translated title and description.

The language links, `hreflang` and the sitemap follow from these.

## Texts

Don't name other companies' products: write "other authoring tools". Say only what the app does today.
