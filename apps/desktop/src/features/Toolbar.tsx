import type { Ref } from 'react'
import { Download, Languages, Plus, Redo2, Search, Undo2, Upload, X } from 'lucide-react'
import type { Filter } from '@/bindings'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { cn } from '@/lib/utils'
import { SyncIndicator } from './SyncIndicator'
import type { AiRunState } from './useAiRun'

export const FILTERS: { id: Filter; label: string; tone: string }[] = [
  { id: 'missing', label: 'Missing', tone: 'data-[on=true]:bg-st-missing-bg data-[on=true]:text-st-missing' },
  { id: 'ai_draft', label: 'AI draft', tone: 'data-[on=true]:bg-st-draft-bg data-[on=true]:text-st-draft' },
  { id: 'outdated', label: 'Outdated', tone: 'data-[on=true]:bg-st-outdated-bg data-[on=true]:text-st-outdated' },
  { id: 'conflict', label: 'Conflict', tone: 'data-[on=true]:bg-st-conflict-bg data-[on=true]:text-st-conflict' },
  { id: 'reviewed', label: 'Reviewed', tone: 'data-[on=true]:bg-st-reviewed-bg data-[on=true]:text-st-reviewed' },
]

const isMac = typeof navigator !== 'undefined' && /Mac|iPhone|iPad/.test(navigator.platform || navigator.userAgent)
export const MOD = isMac ? '⌘' : 'Ctrl+'

export function Toolbar(props: {
  searchRef: Ref<HTMLInputElement>
  search: string
  onSearch: (s: string) => void
  filters: Filter[]
  onToggleFilter: (f: Filter) => void
  onClearFilters: () => void
  canUndo: boolean
  canRedo: boolean
  onUndo: () => void
  onRedo: () => void
  onNewKey: () => void
  onImport: () => void
  onExport: () => void
  onTranslate: () => void
  ai: AiRunState
  shared: boolean
  readOnly: boolean
}) {
  const { ai } = props
  return (
    <header className="shrink-0 border-b bg-panel">
      <div className="flex h-10 items-center gap-1 border-b px-2">
        <Button size="icon" variant="ghost" aria-label="Undo" title={`Undo (${MOD}Z)`} disabled={!props.canUndo || props.readOnly} onClick={props.onUndo}>
          <Undo2 />
        </Button>
        <Button size="icon" variant="ghost" aria-label="Redo" title={`Redo (⇧${MOD}Z)`} disabled={!props.canRedo || props.readOnly} onClick={props.onRedo}>
          <Redo2 />
        </Button>
        <span className="mx-1 h-4 w-px bg-border" />
        <Button variant="ghost" onClick={props.onNewKey} disabled={props.readOnly}>
          <Plus /> Key
        </Button>
        <Button variant="ghost" onClick={props.onImport} disabled={props.readOnly}>
          <Download /> Import
        </Button>
        <Button variant="ghost" onClick={props.onExport}>
          <Upload /> Export
        </Button>
        <Button variant={ai.running ? 'secondary' : 'ghost'} onClick={props.onTranslate} disabled={props.readOnly && !ai.running}>
          <Languages />
          {ai.running ? `Translating ${ai.progress ? `${ai.progress.done}/${ai.progress.total}` : '…'}` : 'Translate'}
        </Button>
        <div className="ml-auto">
          <SyncIndicator shared={props.shared} />
        </div>
      </div>

      <div className="flex items-center gap-2 px-2 py-1.5">
        <div className="relative w-64 min-w-40">
          <Search className="pointer-events-none absolute left-2 top-1/2 size-3.5 -translate-y-1/2 text-muted-foreground" />
          <Input
            ref={props.searchRef}
            type="search"
            aria-label="Search keys and text"
            placeholder={`Search keys and text  ${MOD}F`}
            className="pl-7 pr-6 [&::-webkit-search-cancel-button]:hidden"
            value={props.search}
            onChange={(e) => props.onSearch(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'Escape') props.onSearch('')
              if (e.key === 'Enter' || e.key === 'ArrowDown') {
                e.preventDefault()
                document.querySelector<HTMLElement>('[data-rows-table]')?.focus()
              }
            }}
          />
          {props.search && (
            <button
              className="absolute right-1.5 top-1/2 -translate-y-1/2 rounded p-0.5 text-muted-foreground hover:text-foreground"
              aria-label="Clear search"
              onClick={() => props.onSearch('')}
            >
              <X className="size-3" />
            </button>
          )}
        </div>

        <div className="flex flex-wrap items-center gap-1" role="group" aria-label="Filters (any of)">
          {FILTERS.map((f) => {
            const on = props.filters.includes(f.id)
            return (
              <button
                key={f.id}
                data-on={on}
                aria-pressed={on}
                onClick={() => props.onToggleFilter(f.id)}
                className={cn(
                  'h-6 rounded-full border px-2.5 text-[12px] text-muted-foreground hover:bg-accent hover:text-foreground data-[on=true]:border-transparent data-[on=true]:font-medium',
                  f.tone,
                )}
              >
                {f.label}
              </button>
            )
          })}
          {props.filters.length > 0 && (
            <button className="ml-1 text-[12px] text-muted-foreground underline-offset-2 hover:text-foreground hover:underline" onClick={props.onClearFilters}>
              Clear
            </button>
          )}
        </div>
      </div>
    </header>
  )
}
