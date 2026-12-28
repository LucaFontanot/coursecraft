import { defineConfig, type HeadConfig } from 'vitepress'
import { LOCALES, RELEASES, REPO, SITE, type LocaleKey } from './site'

const locales = Object.entries(LOCALES) as [LocaleKey, (typeof LOCALES)[LocaleKey]][]

/** `it/index.md` becomes `['it', '']`: the locale and the path below it. */
function split(relativePath: string): [LocaleKey, string] {
  const path = relativePath.replace(/(^|\/)index\.md$/, '$1').replace(/\.md$/, '')
  const found = locales.find(([key]) => key !== 'root' && path.startsWith(`${key}/`))
  return found ? [found[0], path.slice(found[0].length + 1)] : ['root', path]
}

export default defineConfig({
  title: 'CourseCraft',
  titleTemplate: false,
  cleanUrls: true,
  appearance: false,
  srcExclude: ['README.md'],
  sitemap: { hostname: SITE },
  locales: Object.fromEntries(locales.map(([key, l]) => [key, { label: l.label, lang: l.lang }])),
  head: [
    ['link', { rel: 'icon', href: '/logo.svg', type: 'image/svg+xml' }],
    ['link', { rel: 'apple-touch-icon', href: '/apple-touch-icon.png' }],
    ['meta', { name: 'theme-color', content: '#ffffff' }],
    // Hides the opening scene before the first paint, only where it is going to play.
    ['script', {}, "matchMedia('(prefers-reduced-motion: reduce)').matches||document.documentElement.classList.add('motion')"],
  ],
  transformHead({ pageData, title, description }): HeadConfig[] {
    if (pageData.isNotFound) return [['meta', { name: 'robots', content: 'noindex' }]]
    const [locale, path] = split(pageData.relativePath)
    const url = SITE + LOCALES[locale].path + path
    const head: HeadConfig[] = [
      ['link', { rel: 'canonical', href: url }],
      ...locales.map(([, l]): HeadConfig => ['link', { rel: 'alternate', hreflang: l.lang, href: SITE + l.path + path }]),
      ['link', { rel: 'alternate', hreflang: 'x-default', href: `${SITE}/${path}` }],
      ['meta', { property: 'og:type', content: 'website' }],
      ['meta', { property: 'og:site_name', content: 'CourseCraft' }],
      ['meta', { property: 'og:locale', content: LOCALES[locale].lang }],
      ['meta', { property: 'og:url', content: url }],
      ['meta', { property: 'og:title', content: title }],
      ['meta', { property: 'og:description', content: description }],
      ['meta', { property: 'og:image', content: `${SITE}/og.jpg` }],
      ['meta', { property: 'og:image:width', content: '1200' }],
      ['meta', { property: 'og:image:height', content: '630' }],
      ['meta', { name: 'twitter:card', content: 'summary_large_image' }],
    ]
    if (pageData.frontmatter.layout === 'landing') {
      head.push(['script', { type: 'application/ld+json' }, JSON.stringify({
        '@context': 'https://schema.org',
        '@type': 'SoftwareApplication',
        name: 'CourseCraft',
        description,
        url,
        inLanguage: LOCALES[locale].lang,
        image: `${SITE}/og.jpg`,
        applicationCategory: 'EducationalApplication',
        operatingSystem: 'macOS, Windows, Linux',
        downloadUrl: RELEASES,
        sameAs: REPO,
        license: 'https://opensource.org/license/mit',
        offers: { '@type': 'Offer', price: 0, priceCurrency: 'USD' },
      })])
    }
    return head
  },
})
