export const SITE = 'https://getcoursecraft.org'
export const REPO = 'https://github.com/ad1-kamath/coursecraft'

/** Every language of the site. The key is the VitePress locale; `root` is served at `/`. */
export const LOCALES = {
  root: { lang: 'en', label: 'English', path: '/' },
  it: { lang: 'it', label: 'Italiano', path: '/it/' },
} as const

export type LocaleKey = keyof typeof LOCALES

/** `it/download.md` becomes `['it', 'download']`: the language and the page below it. */
export function splitPath(relativePath: string): [LocaleKey, string] {
  const path = relativePath.replace(/(^|\/)index\.md$/, '$1').replace(/\.md$/, '')
  const found = (Object.keys(LOCALES) as LocaleKey[]).find((key) => key !== 'root' && path.startsWith(`${key}/`))
  return found ? [found, path.slice(found.length + 1)] : ['root', path]
}
