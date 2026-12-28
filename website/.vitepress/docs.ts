export interface DocsLink { path: string; title: string }

/** The documentation's menu, and the order of its previous and next links. */
export const DOCS: { title: string; pages: DocsLink[] }[] = [
  {
    title: 'Start here',
    pages: [
      { path: '/docs/', title: 'Introduction' },
    ],
  },
  {
    title: 'Installation',
    pages: [
      { path: '/docs/install/', title: 'Before you install' },
      { path: '/docs/install/macos', title: 'macOS' },
      { path: '/docs/install/windows', title: 'Windows' },
      { path: '/docs/install/linux', title: 'Linux' },
      { path: '/docs/install/update', title: 'Update' },
      { path: '/docs/install/troubleshooting', title: 'If it doesn’t start' },
    ],
  },
]

/** The documentation is in English only, so its pages have no other language to offer. */
export const isDocs = (relativePath: string) => relativePath.startsWith('docs/')

/** The group a page belongs to and the page itself. The build stops on a page missing from the menu. */
export function findDoc(path: string): { group: string; page: DocsLink } {
  for (const { title, pages } of DOCS) {
    const page = pages.find((p) => p.path === path)
    if (page) return { group: title, page }
  }
  throw new Error(`${path} is not in the menu of .vitepress/docs.ts`)
}
