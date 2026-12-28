/** True while `since` is newer than the version people can download. */
export function isComing(since: string | undefined, latest: string) {
  if (!since) return false
  const [a, b] = [since, latest].map((v) => v.split('.').map(Number))
  return (a[0] - b[0] || a[1] - b[1] || a[2] - b[2]) > 0
}
