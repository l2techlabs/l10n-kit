import { useCallback, useEffect, useMemo, useReducer, useRef } from 'react'
import type { Filter, Row_Serialize, Sort } from '@/bindings'
import { api } from '@/lib/api'
import { PAGE_SIZE, PageCache, signatureOf } from '@/lib/pageCache'
import { toast } from '@/lib/toast'

export type RowsParams = { ns: string | null; target: string; filters: Filter[]; search: string; sort: Sort }

/**
 * Paged rows for the virtual table. Only pages that intersect the visible range are fetched; pages are
 * cached per query signature and dropped (with a stale fallback, so nothing flashes) on `invalidate()`.
 */
export function useRows(params: RowsParams) {
  const cache = useRef(new PageCache<Row_Serialize>()).current
  const [version, bump] = useReducer((x: number) => x + 1, 0)
  const sig = signatureOf(params)
  // The query that belongs to `sig`. It must not come from a ref updated in an effect: the table (a
  // child) calls `ensure` from its own effect, which runs before this hook's effects, and would fetch
  // the previous query's rows into the new signature's cache.
  // eslint-disable-next-line react-hooks/exhaustive-deps -- `sig` is the value identity of `params`
  const query = useMemo(() => params, [sig])
  const range = useRef({ start: 0, end: 60 })
  const lastTotal = useRef(0)

  const ensure = useCallback(
    (start: number, end: number) => {
      range.current = { start, end }
      const q = query
      const wanted = cache.total(sig) == null ? [0] : cache.missing(sig, start, end)
      for (const page of wanted) {
        if (cache.has(sig, page)) continue
        const token = cache.begin(sig, page)
        api
          .queryRows({
            ns: q.ns,
            target: q.target,
            filters: q.filters,
            search: q.search.trim() || null,
            sort: q.sort,
            offset: page * PAGE_SIZE,
            limit: PAGE_SIZE,
          })
          .then(
            (res) => {
              if (!cache.put(token, res.rows, res.total)) return
              // Once every visible page is fresh, the stale fallback is no longer needed.
              if (cache.missing(sig, range.current.start, range.current.end).length === 0) cache.dropStale()
              bump()
              // The first page told us the total: now fetch the rest of the visible range.
              if (page === 0) ensureRef.current(range.current.start, range.current.end)
            },
            (e) => {
              cache.fail(token)
              toast.error(e)
            },
          )
      }
    },
    [cache, sig, query],
  )
  const ensureRef = useRef(ensure)
  useEffect(() => {
    ensureRef.current = ensure
  })

  // A new query: fetch what is in view.
  useEffect(() => {
    ensure(range.current.start, range.current.end)
  }, [ensure])

  const invalidate = useCallback(() => {
    cache.invalidate(sig)
    bump()
    ensureRef.current(range.current.start, range.current.end)
  }, [cache, sig])

  const known = cache.total(sig)
  if (known != null) lastTotal.current = known

  const total = known ?? lastTotal.current
  return useMemo(
    () => ({
      /** Row count; keeps the previous count while a new query's first page is loading. */
      total,
      loaded: known != null,
      row: (i: number) => cache.row(sig, i),
      ensure,
      invalidate,
      version,
    }),
    [total, known, cache, sig, ensure, invalidate, version],
  )
}
