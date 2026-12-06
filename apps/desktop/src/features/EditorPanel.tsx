import { useEffect, useImperativeHandle, useRef, useState, type Ref } from 'react'
import type { Status } from '@/bindings'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { CellEditor, type CellEditorHandle, type CommitAction } from '@/editor/CellEditor'
import { placeholderMismatch, placeholderNames } from '@/lib/placeholders'
import { cn } from '@/lib/utils'
import { isPlural, isRaw, sortForms, valuePlaceholders, type Value } from '@/lib/values'
import { PlaceholderText } from './ValuePreview'

/** What is being edited: one cell (key × locale). `nonce` forces a reload of the same cell. */
export type EditSession = {
  key: string
  name: string
  loc: string
  value: Value | null
  source: Value | null
  status: Status | null
  isSource: boolean
  nonce: number
}

export type EditorPanelHandle = {
  /** The value as currently typed (plural forms merged), and whether it differs from the stored one. */
  current: () => { value: Value | null; dirty: boolean }
}

function sameValue(a: Value | null, b: Value | null): boolean {
  return JSON.stringify(a ?? null) === JSON.stringify(b ?? null)
}

function buildValue(forms: Record<string, string> | null, arg: string, text: string): Value | null {
  if (forms) {
    const merged = Object.fromEntries(Object.entries(forms).filter(([, v]) => v !== ''))
    return Object.keys(merged).length ? { plural: merged, arg } : null
  }
  return text === '' ? null : text
}

export function EditorPanel({
  ref,
  session,
  categories,
  readOnly,
  onCommit,
  onCancel,
}: {
  ref?: Ref<EditorPanelHandle>
  session: EditSession | null
  categories: (loc: string) => string[]
  readOnly: boolean
  onCommit: (value: Value | null, action: CommitAction) => void
  onCancel: () => void
}) {
  const ed = useRef<CellEditorHandle>(null)
  const [forms, setForms] = useState<Record<string, string> | null>(null)
  const [arg, setArg] = useState('count')
  const [active, setActive] = useState('other')
  const [text, setText] = useState('')
  const raw = !!session && isRaw(session.value)

  // Load a new cell into the one editor instance.
  useEffect(() => {
    if (!session || isRaw(session.value)) {
      setForms(null)
      ed.current?.load('')
      return
    }
    const { value, source } = session
    if (isPlural(value) || (value == null && isPlural(source))) {
      const existing = isPlural(value) ? value.plural : {}
      const keys = sortForms([...categories(session.loc), ...Object.keys(existing)])
      const f = Object.fromEntries(keys.map((k) => [k, existing[k] ?? '']))
      const first = keys.find((k) => !f[k]) ?? keys[0] ?? 'other'
      setForms(f)
      setArg((isPlural(value) && value.arg) || (isPlural(source) && source.arg) || 'count')
      setActive(first)
      setText(f[first] ?? '')
      ed.current?.load(f[first] ?? '')
    } else {
      setForms(null)
      const t = typeof value === 'string' ? value : ''
      setText(t)
      ed.current?.load(t)
    }
    ed.current?.focus()
    // Only a new session reloads the editor; categories are stable per project.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [session])

  const currentForms = () => (forms ? { ...forms, [active]: ed.current?.text() ?? '' } : null)

  useImperativeHandle(ref, () => ({
    current: () => {
      if (!session || isRaw(session.value)) return { value: session?.value ?? null, dirty: false }
      const value = buildValue(currentForms(), arg, ed.current?.text() ?? '')
      return { value, dirty: !sameValue(value, session.value) }
    },
  }))

  const switchForm = (f: string) => {
    if (!forms) return
    const next = { ...forms, [active]: ed.current?.text() ?? '' }
    setForms(next)
    setActive(f)
    setText(next[f] ?? '')
    ed.current?.load(next[f] ?? '')
    ed.current?.focus()
  }

  const commit = (action: CommitAction) => {
    if (!session || readOnly) return
    onCommit(buildValue(currentForms(), arg, ed.current?.text() ?? ''), action)
  }

  // Source text to compare against: the same plural form when the source is plural.
  const src = session?.source
  const srcText = typeof src === 'string' ? src : isPlural(src) ? (src.plural[active] ?? src.plural.other ?? '') : ''
  const srcNames = forms ? valuePlaceholders(src) : placeholderNames(srcText)
  const mismatch = session && !session.isSource ? placeholderMismatch(srcNames, placeholderNames(text)) : { missing: [], extra: [] }
  // A plural "one" form may legitimately drop {count}: only extra placeholders are reported there.
  const showMissing = !forms && mismatch.missing.length > 0

  return (
    <section
      hidden={!session}
      aria-label="Cell editor"
      className="border-b bg-panel px-3 pb-3 pt-2"
    >
      <div className="mb-1.5 flex items-center gap-2">
        <h3 className="text-xs font-semibold">
          Editing <span className="font-mono">{session?.loc}</span>
        </h3>
        {forms && <Badge>plural · {arg}</Badge>}
        {readOnly && <Badge tone="outdated">read-only</Badge>}
      </div>

      {session && !session.isSource && srcText && (
        <div className="mb-2 rounded border bg-background px-2 py-1 text-[12px] text-muted-foreground">
          <span className="mr-1 text-[11px] uppercase tracking-wide">Source</span>
          <PlaceholderText text={srcText} className="selectable text-foreground" />
        </div>
      )}

      {forms && (
        <div role="tablist" aria-label="Plural forms" className="mb-1.5 flex flex-wrap gap-1">
          {Object.keys(forms).map((f) => (
            <button
              key={f}
              role="tab"
              aria-selected={f === active}
              onClick={() => switchForm(f)}
              className={cn(
                'rounded border px-1.5 py-0.5 font-mono text-[11.5px]',
                f === active ? 'border-primary bg-chip text-chip-foreground' : 'hover:bg-accent',
                f !== active && !forms[f] && 'text-st-missing',
              )}
            >
              {f}
            </button>
          ))}
        </div>
      )}

      {raw && session && (
        <div>
          <p className="mb-1 text-xs text-muted-foreground">
            Raw values are kept exactly as imported and cannot be edited here.
          </p>
          <pre className="selectable max-h-48 overflow-auto rounded border bg-background p-2 font-mono text-[11.5px]">
            {JSON.stringify(isRaw(session.value) ? session.value.raw : null, null, 2)}
          </pre>
        </div>
      )}

      <div hidden={raw}>
        <CellEditor
          ref={ed}
          label={session ? `Translation of ${session.name} in ${session.loc}${forms ? `, form ${active}` : ''}` : 'Translation'}
          onCommit={commit}
          onCancel={onCancel}
          onChange={setText}
        />
        {srcNames.length > 0 && (
          <div className="mt-1.5 flex flex-wrap items-center gap-1 text-xs text-muted-foreground">
            Insert:
            {[...new Set(srcNames)].map((n) => (
              <button
                key={n}
                className="ph-chip hover:outline hover:outline-1 hover:outline-ring"
                onClick={() => ed.current?.insert(`{${n}}`)}
                aria-label={`Insert placeholder ${n}`}
              >
                {n}
              </button>
            ))}
          </div>
        )}
        {(showMissing || mismatch.extra.length > 0) && text !== '' && (
          <p className="mt-1.5 text-xs text-st-outdated" role="status">
            Placeholder mismatch
            {showMissing && <> · missing {mismatch.missing.map((n) => `{${n}}`).join(', ')}</>}
            {mismatch.extra.length > 0 && <> · not in source {mismatch.extra.map((n) => `{${n}}`).join(', ')}</>}
          </p>
        )}
        <div className="mt-2 flex flex-wrap items-center gap-2">
          <Button size="sm" onClick={() => commit('stay')} disabled={readOnly}>
            Save
          </Button>
          <Button size="sm" variant="outline" onClick={() => commit('review')} disabled={readOnly}>
            Save as reviewed
          </Button>
          <Button size="sm" variant="ghost" onClick={onCancel}>
            Cancel
          </Button>
          <span className="ml-auto text-[11px] text-muted-foreground">Tab next · ⌘/Ctrl+↵ reviewed · Esc cancel</span>
        </div>
      </div>
    </section>
  )
}
