import { useCallback, useEffect, useState, type FormEvent } from 'react'
import { Pencil, Plus, Trash2 } from 'lucide-react'
import type { GlossaryBody_Serialize, ProjectInfo_Serialize } from '@/bindings'
import { api, on } from '@/lib/api'
import { attempt } from '@/lib/toast'
import { Button } from '@/components/ui/button'
import { Field, Input } from '@/components/ui/input'
import { Checkbox } from '@/components/ui/checkbox'
import { Badge } from '@/components/ui/badge'
import { Confirm } from '@/components/ui/confirm'

type Draft = { gid: string; source: string; targets: Record<string, string>; note: string; dnt: boolean }

const toDraft = (e?: GlossaryBody_Serialize): Draft => ({
  gid: e?.gid ?? '',
  source: e?.source ?? '',
  targets: { ...(e?.targets ?? {}) },
  note: e?.note ?? '',
  dnt: e?.dnt ?? false,
})

export function Glossary({ project }: { project: ProjectInfo_Serialize }) {
  const [list, setList] = useState<GlossaryBody_Serialize[] | null>(null)
  const [draft, setDraft] = useState<Draft | null>(null)
  const [deleting, setDeleting] = useState<GlossaryBody_Serialize | null>(null)
  const targetLocales = project.locales.filter((l) => l !== project.source_locale)

  const load = useCallback(async () => {
    const res = await attempt(api.glossaryList())
    if (res) setList([...res].sort((a, b) => a.source.localeCompare(b.source)))
  }, [])

  useEffect(() => {
    load()
    return on('project-changed', () => {
      load()
    })
  }, [load])

  async function save(e: FormEvent) {
    e.preventDefault()
    if (!draft) return
    const targets = Object.fromEntries(
      Object.entries(draft.targets)
        .map(([k, v]) => [k, v.trim()] as const)
        .filter(([, v]) => v !== ''),
    )
    const ok = await attempt(
      api.glossarySave({ gid: draft.gid, source: draft.source.trim(), targets, note: draft.note.trim() || null, dnt: draft.dnt }),
    )
    if (ok !== undefined) {
      setDraft(null)
      load()
    }
  }

  return (
    <div className="flex h-full min-h-0 flex-col">
      <div className="flex items-center justify-between px-4 py-2">
        <p className="text-xs text-muted-foreground">
          Terms the AI must translate consistently. Do-not-translate terms are kept as they are.
        </p>
        <Button size="sm" variant="outline" onClick={() => setDraft(toDraft())}>
          <Plus /> Add term
        </Button>
      </div>

      {draft && (
        <form className="mx-4 mb-3 flex flex-col gap-3 rounded-md border bg-panel p-3" onSubmit={save}>
          <h3 className="text-sm font-semibold">{draft.gid ? 'Edit term' : 'New term'}</h3>
          <div className="grid grid-cols-2 gap-3">
            <Field label={`Source term (${project.source_locale ?? 'source'})`} htmlFor="gl-source">
              <Input id="gl-source" required value={draft.source} onChange={(e) => setDraft({ ...draft, source: e.target.value })} />
            </Field>
            <Field label="Note" htmlFor="gl-note">
              <Input id="gl-note" value={draft.note} onChange={(e) => setDraft({ ...draft, note: e.target.value })} />
            </Field>
            {!draft.dnt &&
              targetLocales.map((loc) => (
                <Field key={loc} label={loc} htmlFor={`gl-t-${loc}`}>
                  <Input
                    id={`gl-t-${loc}`}
                    dir="auto"
                    value={draft.targets[loc] ?? ''}
                    onChange={(e) => setDraft({ ...draft, targets: { ...draft.targets, [loc]: e.target.value } })}
                  />
                </Field>
              ))}
          </div>
          <label className="flex items-center gap-2 text-[13px]">
            <Checkbox checked={draft.dnt} onCheckedChange={(c) => setDraft({ ...draft, dnt: c === true })} />
            Do not translate
          </label>
          <div className="flex gap-2">
            <Button type="submit" disabled={!draft.source.trim()}>
              Save term
            </Button>
            <Button variant="outline" onClick={() => setDraft(null)}>
              Cancel
            </Button>
          </div>
        </form>
      )}

      <div className="min-h-0 flex-1 overflow-auto px-4 pb-4">
        {list?.length === 0 ? (
          <p className="py-6 text-center text-[13px] text-muted-foreground">No glossary terms yet.</p>
        ) : (
          <table className="w-full table-fixed border-collapse text-[13px]">
            <thead className="sticky top-0 bg-background text-left text-xs text-muted-foreground">
              <tr className="border-b">
                <th className="w-1/4 py-1.5 pr-2 font-medium">Source term</th>
                <th className="py-1.5 pr-2 font-medium">Translations</th>
                <th className="w-1/4 py-1.5 pr-2 font-medium">Note</th>
                <th className="w-16 py-1.5">
                  <span className="sr-only">Actions</span>
                </th>
              </tr>
            </thead>
            <tbody>
              {list?.map((g) => (
                <tr key={g.gid} className="border-b align-top hover:bg-accent/50">
                  <td className="selectable truncate py-1.5 pr-2 font-medium">{g.source}</td>
                  <td className="py-1.5 pr-2">
                    {g.dnt ? (
                      <Badge tone="primary">Do not translate</Badge>
                    ) : (
                      <span className="selectable line-clamp-2 text-muted-foreground" dir="auto">
                        {Object.entries(g.targets)
                          .map(([loc, t]) => `${loc}: ${t}`)
                          .join(' · ') || '—'}
                      </span>
                    )}
                  </td>
                  <td className="selectable truncate py-1.5 pr-2 text-muted-foreground">{g.note}</td>
                  <td className="py-1 text-right whitespace-nowrap">
                    <Button size="iconSm" variant="ghost" aria-label={`Edit ${g.source}`} onClick={() => setDraft(toDraft(g))}>
                      <Pencil />
                    </Button>
                    <Button size="iconSm" variant="ghost" aria-label={`Delete ${g.source}`} onClick={() => setDeleting(g)}>
                      <Trash2 />
                    </Button>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
      </div>

      <Confirm
        open={deleting != null}
        onOpenChange={(o) => !o && setDeleting(null)}
        title="Delete term?"
        description={`"${deleting?.source}" will be removed from the glossary for everyone who syncs this project.`}
        confirmLabel="Delete"
        onConfirm={async () => {
          if (!deleting) return
          const ok = await attempt(api.glossaryDelete(deleting))
          if (ok !== undefined) load()
        }}
      />
    </div>
  )
}
