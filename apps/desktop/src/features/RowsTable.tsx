import { useEffect, useRef, type KeyboardEvent, type MouseEvent } from 'react'
import { useVirtualizer } from '@tanstack/react-virtual'
import { ArrowDown, ArrowUp } from 'lucide-react'
import type { Row_Serialize, Sort } from '@/bindings'
import { Badge } from '@/components/ui/badge'
import { cn } from '@/lib/utils'
import type { useRows } from './useRows'
import { ValuePreview } from './ValuePreview'

export const ROW_HEIGHT = 46
const OVERSCAN = 12

export function RowBadges({ row, isSource }: { row: Row_Serialize; isSource: boolean }) {
  return (
    <>
      {row.duplicate_name && <Badge tone="dup">duplicate name</Badge>}
      {!row.translate && <Badge>no translate</Badge>}
      {row.missing && <Badge tone="missing">missing</Badge>}
      {row.conflict && <Badge tone="conflict">conflict</Badge>}
      {!isSource && row.outdated && <Badge tone="outdated">outdated</Badge>}
      {!row.missing && row.status === 'ai_draft' && <Badge tone="draft">AI draft</Badge>}
      {!row.missing && row.status === 'reviewed' && <Badge tone="reviewed">reviewed</Badge>}
    </>
  )
}

type Props = {
  rows: ReturnType<typeof useRows>
  sourceLocale: string
  target: string
  selectedIndex: number
  selectedKeys: Set<string>
  /** Bumped when the selection moved by keyboard, to scroll it into view. */
  scrollNonce: number
  sort: Sort
  onSort: (s: Sort) => void
  onSelect: (index: number, row: Row_Serialize, e: { shift: boolean; mod: boolean }) => void
  onActivate: (index: number) => void
  onKeyDown: (e: KeyboardEvent<HTMLDivElement>) => void
  emptyText: string
}

export function RowsTable(props: Props) {
  const { rows, selectedIndex, scrollNonce } = props
  const scroller = useRef<HTMLDivElement>(null)
  const v = useVirtualizer({
    count: rows.total,
    getScrollElement: () => scroller.current,
    estimateSize: () => ROW_HEIGHT,
    overscan: OVERSCAN,
  })
  const items = v.getVirtualItems()
  const first = items[0]?.index ?? 0
  const last = items[items.length - 1]?.index ?? 0
  const { ensure } = rows

  // Fetch only the pages that are in view.
  useEffect(() => {
    ensure(first, Math.max(first, last))
  }, [first, last, ensure])

  useEffect(() => {
    if (selectedIndex >= 0 && scrollNonce > 0) v.scrollToIndex(selectedIndex, { align: 'auto' })
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [scrollNonce])

  const sortIcon = props.sort === 'name' ? <ArrowUp /> : props.sort === 'name_desc' ? <ArrowDown /> : null
  const nextSort: Record<Sort, Sort> = { position: 'name', name: 'name_desc', name_desc: 'position' }
  const sortLabel = { position: 'file order', name: 'name A to Z', name_desc: 'name Z to A' }[props.sort]
  const isSource = props.target === props.sourceLocale

  const click = (i: number, row: Row_Serialize | undefined) => (e: MouseEvent) => {
    if (row) props.onSelect(i, row, { shift: e.shiftKey, mod: e.metaKey || e.ctrlKey })
  }

  const activeId = selectedIndex >= 0 ? `row-${selectedIndex}` : undefined

  return (
    <div className="flex min-h-0 min-w-0 flex-1 flex-col">
      <div
        className="grid shrink-0 grid-cols-[minmax(180px,0.8fr)_1fr_1fr] border-b bg-panel text-xs font-medium text-muted-foreground"
        role="presentation"
      >
        <button
          className="flex items-center gap-1 px-3 py-1.5 text-left hover:text-foreground"
          onClick={() => props.onSort(nextSort[props.sort])}
          title={`Sorted by ${sortLabel}. Click to change.`}
        >
          Key {sortIcon}
        </button>
        <div className="px-3 py-1.5">Source · {props.sourceLocale || '—'}</div>
        <div className="px-3 py-1.5">Target · {props.target || '—'}</div>
      </div>
      <div
        ref={scroller}
        className="relative min-h-0 flex-1 overflow-auto focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring"
        tabIndex={0}
        role="grid"
        aria-label="Translation keys"
        aria-rowcount={rows.total}
        aria-activedescendant={activeId}
        aria-multiselectable
        onKeyDown={props.onKeyDown}
        data-rows-table
      >
        {rows.loaded && rows.total === 0 && (
          <p className="p-6 text-center text-[13px] text-muted-foreground">{props.emptyText}</p>
        )}
        <div style={{ height: v.getTotalSize(), position: 'relative' }}>
          {items.map((it) => {
            const row = rows.row(it.index)
            const selected = it.index === selectedIndex
            const inMulti = !!row && props.selectedKeys.has(row.key)
            return (
              <div
                key={it.key}
                id={`row-${it.index}`}
                role="row"
                aria-rowindex={it.index + 1}
                aria-selected={selected || inMulti}
                className={cn(
                  'absolute left-0 top-0 grid w-full grid-cols-[minmax(180px,0.8fr)_1fr_1fr] border-b border-border/70 text-[13px]',
                  selected ? 'bg-selected-strong' : inMulti ? 'bg-selected' : 'hover:bg-accent/60',
                )}
                style={{ height: ROW_HEIGHT, transform: `translateY(${it.start}px)` }}
                onMouseDown={click(it.index, row)}
                onDoubleClick={() => row && props.onActivate(it.index)}
              >
                {row ? (
                  <>
                    <div role="gridcell" className="flex min-w-0 flex-col justify-center gap-0.5 px-3">
                      <span className="truncate font-mono text-[12px]" title={row.name}>
                        {row.name}
                      </span>
                      <span className="flex h-4 gap-1 overflow-hidden">
                        <RowBadges row={row} isSource={isSource} />
                      </span>
                    </div>
                    <div role="gridcell" className="flex min-w-0 items-center px-3 leading-4">
                      <ValuePreview value={row.source} empty="(empty)" />
                    </div>
                    <div role="gridcell" className="flex min-w-0 items-center px-3 leading-4">
                      <ValuePreview value={row.target} empty={row.translate ? 'Missing' : 'Not translated'} />
                    </div>
                  </>
                ) : (
                  <div role="gridcell" className="col-span-3 flex items-center gap-3 px-3" aria-busy>
                    <span className="h-2.5 w-40 rounded bg-muted" />
                    <span className="h-2.5 w-64 rounded bg-muted" />
                  </div>
                )}
              </div>
            )
          })}
        </div>
      </div>
      <div className="flex h-6 shrink-0 items-center gap-3 border-t bg-panel px-3 text-[11.5px] text-muted-foreground">
        <span>{rows.loaded ? `${rows.total.toLocaleString()} keys` : 'Loading…'}</span>
        {props.selectedKeys.size > 1 && <span>{props.selectedKeys.size} selected</span>}
      </div>
    </div>
  )
}
