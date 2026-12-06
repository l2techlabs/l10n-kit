import { describe, expect, test } from 'vitest'
import { PageCache, pagesForRange, signatureOf } from './pageCache'

describe('pagesForRange', () => {
  test('covers the visible rows only', () => {
    expect(pagesForRange(0, 30, 50_000)).toEqual([0])
    expect(pagesForRange(190, 215, 50_000)).toEqual([0, 1])
    expect(pagesForRange(25_010, 25_050, 50_000)).toEqual([125])
  })
  test('clamps to the total', () => {
    expect(pagesForRange(390, 450, 401)).toEqual([1, 2])
    expect(pagesForRange(500, 520, 401)).toEqual([])
    expect(pagesForRange(0, 40, 0)).toEqual([])
  })
  test('unknown total still asks for the first page in view', () => {
    expect(pagesForRange(0, 40, null)).toEqual([0])
  })
})

describe('PageCache', () => {
  const sig = signatureOf({ ns: null, target: 'de', filters: ['missing'], search: '', sort: 'position' })

  test('fetches only missing pages and never twice in flight', () => {
    const c = new PageCache<number>()
    expect(c.missing(sig, 0, 30)).toEqual([0])
    const t0 = c.begin(sig, 0)
    expect(c.missing(sig, 0, 30)).toEqual([])
    c.put(t0, Array.from({ length: 200 }, (_, i) => i), 1000)
    expect(c.total(sig)).toBe(1000)
    expect(c.row(sig, 5)).toBe(5)
    expect(c.missing(sig, 150, 450)).toEqual([1, 2])
  })

  test('signatures are cached separately; filter order does not matter', () => {
    const a = signatureOf({ ns: null, target: 'de', filters: ['missing', 'conflict'], search: ' x ', sort: 'name' })
    const b = signatureOf({ ns: null, target: 'de', filters: ['conflict', 'missing'], search: 'x', sort: 'name' })
    expect(a).toBe(b)
    const c = new PageCache<number>()
    c.put(c.begin(a, 0), [1], 1)
    expect(c.row(sig, 0)).toBeUndefined()
    expect(c.row(b, 0)).toBe(1)
  })

  test('invalidate drops pages, keeps a stale fallback and ignores late results', () => {
    const c = new PageCache<string>()
    const late = c.begin(sig, 1)
    c.put(c.begin(sig, 0), ['old'], 300)
    c.invalidate(sig)
    expect(c.has(sig, 0)).toBe(false)
    expect(c.missing(sig, 0, 10)).toEqual([0]) // must refetch
    expect(c.row(sig, 0)).toBe('old') // but nothing flashes meanwhile
    expect(c.put(late, ['too late'], 300)).toBe(false)
    expect(c.row(sig, 200)).toBeUndefined()
    c.put(c.begin(sig, 0), ['new'], 300)
    c.dropStale()
    expect(c.row(sig, 0)).toBe('new')
  })

  test('limits memory per signature', () => {
    const c = new PageCache<number>(4, 3)
    for (let p = 0; p < 5; p++) c.put(c.begin(sig, p), [p], 5000)
    expect(c.has(sig, 0)).toBe(false)
    expect(c.has(sig, 4)).toBe(true)
  })
})
