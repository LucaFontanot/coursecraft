export const SITE = 'https://getcoursecraft.org'
export const REPO = 'https://github.com/ad1-kamath/coursecraft'
export const RELEASES = `${REPO}/releases/latest`

/** Every language of the site. The key is the VitePress locale; `root` is served at `/`. */
export const LOCALES = {
  root: { lang: 'en', label: 'English', path: '/' },
  it: { lang: 'it', label: 'Italiano', path: '/it/' },
} as const

export type LocaleKey = keyof typeof LOCALES
