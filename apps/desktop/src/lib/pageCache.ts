/**
 * Page cache for the virtual table. Rows are fetched in fixed pages (200 rows) per query signature
 * (namespace, target, filters, search, sort). Only pages that intersect the visible range are fetched.
 */
export const PAGE_SIZE = 200

/** Page numbers that cover rows [start, end] (inclusive), clamped to the total when known. */
export function pagesForRange(start: number, end: number, total: number | null, pageSize = PAGE_SIZE): number[] {
  start = Math.max(0, start)
  const last = total == null ? end : Math.min(end, total - 1)
  if (last < start) return []
  const first = Math.floor(start / pageSize)
  const lastPage = Math.floor(last / pageSize)
  const out: number[] = []
  for (let p = first; p <= lastPage; p++) out.push(p)
  return out
}

export function signatureOf(q: { ns: string | null; target: string; filters: string[]; search: string; sort: string }): string {
  return JSON.stringify([q.ns, q.target, [...q.filters].sort(), q.search.trim(), q.sort])
}

type Entry<R> = { pages: Map<number, R[]>; total: number | null }

export class PageCache<R> {
  private sigs = new Map<string, Entry<R>>()
  /** Pages from before the last invalidation: shown until fresh data replaces them, never refetched. */
  private stale = new Map<string, Entry<R>>()
  private inflight = new Set<string>()
  private generation = 0

  constructor(
    private maxSignatures = 4,
    private maxPagesPerSignature = 80,
  ) {}

  private entry(sig: string): Entry<R> {
    let e = this.sigs.get(sig)
    if (e) {
      // LRU: move to the end.
      this.sigs.delete(sig)
      this.sigs.set(sig, e)
      return e
    }
    e = { pages: new Map(), total: null }
    this.sigs.set(sig, e)
    while (this.sigs.size > this.maxSignatures) this.sigs.delete(this.sigs.keys().next().value as string)
    return e
  }

  total(sig: string): number | null {
    return this.sigs.get(sig)?.total ?? this.stale.get(sig)?.total ?? null
  }

  row(sig: string, index: number, pageSize = PAGE_SIZE): R | undefined {
    const p = Math.floor(index / pageSize)
    const off = index - p * pageSize
    return this.sigs.get(sig)?.pages.get(p)?.[off] ?? this.stale.get(sig)?.pages.get(p)?.[off]
  }

  has(sig: string, page: number): boolean {
    return !!this.sigs.get(sig)?.pages.has(page)
  }

  /** Pages of the range that are neither cached nor already being fetched. */
  missing(sig: string, start: number, end: number, pageSize = PAGE_SIZE): number[] {
    return pagesForRange(start, end, this.total(sig), pageSize).filter(
      (p) => !this.has(sig, p) && !this.inflight.has(`${this.generation}|${sig}|${p}`),
    )
  }

  /** Marks a fetch as started; returns a token to pass to `put`. */
  begin(sig: string, page: number): string {
    const token = `${this.generation}|${sig}|${page}`
    this.inflight.add(token)
    return token
  }

  /** Stores a fetched page. Results from before an invalidation are ignored. Returns whether it was stored. */
  put(token: string, rows: R[], total: number | null): boolean {
    this.inflight.delete(token)
    const [gen, ...rest] = token.split('|')
    const page = Number(rest.pop())
    const sig = rest.join('|')
    if (Number(gen) !== this.generation) return false
    const e = this.entry(sig)
    e.pages.set(page, rows)
    e.total = total
    while (e.pages.size > this.maxPagesPerSignature) e.pages.delete(e.pages.keys().next().value as number)
    return true
  }

  fail(token: string) {
    this.inflight.delete(token)
  }

  /**
   * Drops everything (project changed). The current signature's pages are kept as a stale fallback so
   * the table does not flash empty while the visible pages are refetched.
   */
  invalidate(keepStaleFor?: string) {
    this.generation++
    this.inflight.clear()
    const keep = keepStaleFor ? this.sigs.get(keepStaleFor) : undefined
    this.stale = new Map(keep ? [[keepStaleFor as string, keep]] : [])
    this.sigs.clear()
  }

  /** Forget the stale fallback (after the fresh pages for the visible range arrived). */
  dropStale() {
    this.stale.clear()
  }
}
