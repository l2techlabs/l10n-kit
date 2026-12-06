import { useEffect, useState, type ReactNode, type Ref } from 'react'
import { History, Trash2 } from 'lucide-react'
import type { CellInfo_Serialize, KeyBody_Serialize, KeyDetail_Serialize, Platform, ProjectInfo_Serialize, Status } from '@/bindings'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Checkbox, Switch } from '@/components/ui/checkbox'
import { Confirm } from '@/components/ui/confirm'
import { Input, Textarea } from '@/components/ui/input'
import type { CommitAction } from '@/editor/CellEditor'
import { api } from '@/lib/api'
import { attempt } from '@/lib/toast'
import { APP_PLATFORMS, PLATFORM_LABEL, cn, formatTime } from '@/lib/utils'
import { isEmptyValue, type Value } from '@/lib/values'
import { EditorPanel, type EditSession, type EditorPanelHandle } from './EditorPanel'
import { ValuePreview } from './ValuePreview'

function Section({ title, children, action }: { title: string; children: ReactNode; action?: ReactNode }) {
  return (
    <section className="border-b px-3 py-2.5">
      <div className="mb-1.5 flex items-center justify-between">
        <h3 className="text-[11px] font-semibold uppercase tracking-wide text-muted-foreground">{title}</h3>
        {action}
      </div>
      {children}
    </section>
  )
}

function StatusBadges({ cell, isSource, translate }: { cell: CellInfo_Serialize | undefined; isSource: boolean; translate: boolean }) {
  const empty = !cell || isEmptyValue(cell.value)
  return (
    <span className="flex flex-wrap gap-1">
      {empty && translate && <Badge tone="missing">missing</Badge>}
      {cell?.conflict && <Badge tone="conflict">conflict</Badge>}
      {!empty && !isSource && cell?.outdated && <Badge tone="outdated">outdated</Badge>}
      {!empty && cell?.status === 'ai_draft' && <Badge tone="draft">AI draft</Badge>}
      {!empty && cell?.status === 'reviewed' && <Badge tone="reviewed">reviewed</Badge>}
    </span>
  )
}

type Props = {
  project: ProjectInfo_Serialize
  detail: KeyDetail_Serialize | null
  /** The key selected in the table, when its detail is still loading. */
  pending: boolean
  session: EditSession | null
  editorRef: Ref<EditorPanelHandle>
  categories: (loc: string) => string[]
  onEdit: (loc: string, cell: CellInfo_Serialize | undefined) => void
  onCommit: (value: Value | null, action: CommitAction) => void
  onCancel: () => void
  onDeleted: () => void
}

export function Inspector(props: Props) {
  const { project, detail, session } = props
  const ro = project.read_only
  return (
    <aside className="flex w-[360px] shrink-0 flex-col overflow-hidden border-l bg-background" aria-label="Inspector">
      <div className="min-h-0 flex-1 overflow-y-auto">
        {/* The single editor instance stays mounted; it is shown only while a cell is being edited. */}
        <EditorPanel
          ref={props.editorRef}
          session={session}
          categories={props.categories}
          readOnly={ro}
          onCommit={props.onCommit}
          onCancel={props.onCancel}
        />
        {detail ? (
          <KeyDetailView key={detail.key.key} {...props} detail={detail} />
        ) : (
          <p className="p-6 text-center text-[13px] text-muted-foreground">
            {props.pending ? 'Loading…' : 'Select a key to see all its translations, placeholders and history.'}
          </p>
        )}
      </div>
    </aside>
  )
}

function KeyDetailView({ project, detail, session, onEdit, onDeleted }: Props & { detail: KeyDetail_Serialize }) {
  const body = detail.key
  const ro = project.read_only
  const [name, setName] = useState(body.name)
  const [desc, setDesc] = useState(body.desc ?? '')
  const [confirmDelete, setConfirmDelete] = useState(false)
  useEffect(() => setName(body.name), [body.name])
  useEffect(() => setDesc(body.desc ?? ''), [body.desc])

  const save = (patch: Partial<KeyBody_Serialize>) => attempt(api.updateKey({ ...body, ...patch }))
  const rename = () => {
    const n = name.trim()
    if (n && n !== body.name) attempt(api.renameKey(body.key, n)).then((r) => r === undefined && setName(body.name))
    else setName(body.name)
  }

  const src = project.source_locale ?? ''
  const locales = [...project.locales].sort((a, b) => (a === src ? -1 : b === src ? 1 : a.localeCompare(b)))
  const cells = new Map(detail.cells.map((c) => [c.loc, c]))
  const nsName = project.namespaces.find((n) => n.id === body.ns)?.name ?? body.ns
  const translate = body.translate ?? true

  return (
    <>
      <Section
        title={`Key · ${nsName}`}
        action={
          <Button size="iconSm" variant="ghost" aria-label="Delete key" title="Delete key" disabled={ro} onClick={() => setConfirmDelete(true)}>
            <Trash2 />
          </Button>
        }
      >
        <label className="sr-only" htmlFor="key-name">
          Key name
        </label>
        <Input
          id="key-name"
          className="font-mono text-[12.5px]"
          value={name}
          disabled={ro}
          onChange={(e) => setName(e.target.value)}
          onBlur={rename}
          onKeyDown={(e) => {
            if (e.key === 'Enter') e.currentTarget.blur()
            if (e.key === 'Escape') {
              setName(body.name)
              e.currentTarget.blur()
            }
          }}
        />
      </Section>

      <Section title="Translations">
        <ul className="-mx-1 flex flex-col">
          {locales.map((loc) => {
            const cell = cells.get(loc)
            const editing = session?.key === body.key && session.loc === loc
            const filled = !!cell && !isEmptyValue(cell.value)
            const setStatus = (s: Status) => attempt(api.setStatus(body.key, loc, s))
            return (
              <li key={loc} className={cn('rounded px-1 py-1.5', editing && 'bg-selected')}>
                <div className="flex items-center gap-1.5">
                  <span className="font-mono text-[11.5px] font-semibold">{loc}</span>
                  {loc === src && <Badge tone="primary">source</Badge>}
                  <StatusBadges cell={cell} isSource={loc === src} translate={translate} />
                  {filled && !ro && (
                    <span className="ml-auto flex gap-0.5">
                      <StatusButton active={cell.status === 'translated'} onClick={() => setStatus('translated')}>
                        Translated
                      </StatusButton>
                      <StatusButton active={cell.status === 'reviewed'} onClick={() => setStatus('reviewed')}>
                        Reviewed
                      </StatusButton>
                    </span>
                  )}
                </div>
                <button
                  className="mt-0.5 block w-full rounded px-1 py-0.5 text-left text-[13px] hover:bg-accent disabled:hover:bg-transparent"
                  onClick={() => onEdit(loc, cell)}
                  disabled={ro}
                  aria-label={`Edit ${loc}`}
                >
                  <ValuePreview value={cell?.value} empty={translate || loc === src ? 'Empty. Click to translate.' : 'Not translated: translation is off for this key.'} className="line-clamp-3" />
                </button>
                {cell?.conflict && <ConflictPicker keyId={body.key} cell={cell} readOnly={ro} />}
              </li>
            )
          })}
        </ul>
      </Section>

      <Section title="Description">
        <label className="sr-only" htmlFor="key-desc">
          Description
        </label>
        <Textarea
          id="key-desc"
          value={desc}
          disabled={ro}
          placeholder="Context for translators"
          onChange={(e) => setDesc(e.target.value)}
          onBlur={() => desc !== (body.desc ?? '') && save({ desc: desc || undefined })}
        />
      </Section>

      <Section title="Placeholders">
        {body.placeholders?.length ? (
          <table className="w-full text-[12px]">
            <thead className="text-left text-muted-foreground">
              <tr>
                <th className="pb-1 font-medium">#</th>
                <th className="pb-1 font-medium">Name</th>
                <th className="pb-1 font-medium">Type</th>
                <th className="pb-1 font-medium">Specifiers</th>
              </tr>
            </thead>
            <tbody>
              {body.placeholders.map((p, i) => (
                <tr key={i} className="border-t align-top">
                  <td className="py-1 pr-2 text-muted-foreground">{i + 1}</td>
                  <td className="py-1 pr-2">
                    <span className="ph-chip">{p.name}</span>
                  </td>
                  <td className="py-1 pr-2">{p.type}</td>
                  <td className="selectable py-1 font-mono text-[11px] text-muted-foreground">
                    {Object.entries(p.spec ?? {})
                      .map(([k, v]) => `${k} ${v}`)
                      .join(' · ') || '—'}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        ) : (
          <p className="text-xs text-muted-foreground">No placeholders.</p>
        )}
      </Section>

      <PlatformsSection body={body} readOnly={ro} translate={translate} onSave={save} />

      <Section title="History">
        {detail.history.length ? (
          <ol className="flex flex-col gap-1.5">
            {detail.history.map((h) => (
              <li key={h.id} className="flex gap-2 text-[12px]">
                <History className="mt-0.5 size-3 shrink-0 text-muted-foreground" />
                <div className="min-w-0">
                  <p className="break-words">
                    {h.loc && <span className="mr-1 font-mono text-[11px] font-semibold">{h.loc}</span>}
                    {h.summary}
                    {h.pending && <span className="ml-1 text-muted-foreground">(not synced yet)</span>}
                  </p>
                  <p className="text-[11px] text-muted-foreground">
                    {h.author} · {formatTime(h.time)}
                  </p>
                </div>
              </li>
            ))}
          </ol>
        ) : (
          <p className="text-xs text-muted-foreground">No history.</p>
        )}
      </Section>

      <Confirm
        open={confirmDelete}
        onOpenChange={setConfirmDelete}
        title={`Delete “${body.name}”?`}
        description="The key and all its translations are removed. You can undo this during this session."
        confirmLabel="Delete key"
        onConfirm={() => attempt(api.deleteKey(body.key)).then((r) => r !== undefined && onDeleted())}
      />
    </>
  )
}

function StatusButton({ active, onClick, children }: { active: boolean; onClick: () => void; children: ReactNode }) {
  return (
    <button
      aria-pressed={active}
      onClick={onClick}
      className={cn(
        'rounded border px-1.5 text-[11px] leading-[18px]',
        active ? 'border-transparent bg-chip text-chip-foreground' : 'text-muted-foreground hover:bg-accent hover:text-foreground',
      )}
    >
      {children}
    </button>
  )
}

function ConflictPicker({ keyId, cell, readOnly }: { keyId: string; cell: CellInfo_Serialize; readOnly: boolean }) {
  return (
    <div className="mt-1.5 rounded border border-st-conflict/40 bg-st-conflict-bg/50 p-2">
      <p className="mb-1.5 text-[12px] font-medium text-st-conflict">
        {cell.heads.length} versions were edited at the same time. The newest one is shown.
      </p>
      <ul className="flex flex-col gap-1.5">
        {cell.heads.map((h, i) => (
          <li key={h.id} className="rounded border bg-background p-1.5">
            <ValuePreview value={h.value} empty="(empty)" className="line-clamp-3 text-[13px]" />
            <div className="mt-1 flex items-center gap-2 text-[11px] text-muted-foreground">
              <span className="min-w-0 flex-1 truncate">
                {h.author} · {formatTime(h.time)}
                {i === 0 && ' · shown'}
              </span>
              <Button size="sm" variant="outline" disabled={readOnly} onClick={() => attempt(api.resolveConflict(keyId, cell.loc, h.id))}>
                Use this version
              </Button>
            </div>
          </li>
        ))}
      </ul>
    </div>
  )
}

function PlatformsSection({
  body,
  readOnly,
  translate,
  onSave,
}: {
  body: KeyBody_Serialize
  readOnly: boolean
  translate: boolean
  onSave: (patch: Partial<KeyBody_Serialize>) => void
}) {
  const all = body.platforms == null
  const on = (p: Platform) => all || body.platforms!.includes(p)
  const toggle = (p: Platform, v: boolean) => {
    const next = APP_PLATFORMS.filter((x) => (x === p ? v : on(x)))
    // Absent means all platforms.
    onSave({ platforms: next.length === APP_PLATFORMS.length ? undefined : next })
  }
  const [names, setNames] = useState<Record<string, string>>(body.names ?? {})
  useEffect(() => setNames(body.names ?? {}), [body.names])
  const saveNames = () => {
    const clean = Object.fromEntries(Object.entries(names).map(([k, v]) => [k, v.trim()]).filter(([, v]) => v))
    if (JSON.stringify(clean) !== JSON.stringify(body.names ?? {})) onSave({ names: clean })
  }
  return (
    <Section title="Platforms">
      <div className="mb-2 flex items-center gap-2">
        <Switch id="key-translate" checked={translate} disabled={readOnly} onCheckedChange={(v) => onSave({ translate: v })} />
        <label htmlFor="key-translate" className="text-[13px]">
          Translate this key
        </label>
      </div>
      <p className="mb-1.5 text-xs text-muted-foreground">
        Exported to {all ? 'all platforms' : 'the ticked platforms'}. Leave a name empty to use the default. Spreadsheet exports
        always include the key under its own name.
      </p>
      <div className="flex flex-col gap-1.5">
        {APP_PLATFORMS.map((p) => (
          <div key={p} className="grid grid-cols-[16px_96px_1fr] items-center gap-2">
            <Checkbox id={`plat-${p}`} checked={on(p)} disabled={readOnly} onCheckedChange={(v) => toggle(p, v === true)} />
            <label htmlFor={`plat-${p}`} className="truncate text-[12.5px]">
              {PLATFORM_LABEL[p]}
            </label>
            <Input
              aria-label={`${PLATFORM_LABEL[p]} key name`}
              className="h-6 font-mono text-[11.5px]"
              placeholder="default name"
              value={names[p] ?? ''}
              disabled={readOnly || !on(p)}
              onChange={(e) => setNames({ ...names, [p]: e.target.value })}
              onBlur={saveNames}
            />
          </div>
        ))}
      </div>
    </Section>
  )
}
