import { useState, type FormEvent } from 'react'
import { LogOut, Plus, Settings, X } from 'lucide-react'
import type { LocaleStats, ProjectInfo_Serialize } from '@/bindings'
import { Button } from '@/components/ui/button'
import { Confirm } from '@/components/ui/confirm'
import { Input } from '@/components/ui/input'
import { api } from '@/lib/api'
import { attempt, toast } from '@/lib/toast'
import { cn } from '@/lib/utils'

const LOCALE_RE = /^[A-Za-z]{2,3}([-_][A-Za-z0-9]{2,8})*$/

function Heading({ children, onAdd, addLabel, disabled }: { children: string; onAdd: () => void; addLabel: string; disabled?: boolean }) {
  return (
    <div className="flex items-center justify-between px-3 pb-1 pt-3">
      <h2 className="text-[11px] font-semibold uppercase tracking-wide text-muted-foreground">{children}</h2>
      <Button size="iconSm" variant="ghost" className="size-5" aria-label={addLabel} title={addLabel} onClick={onAdd} disabled={disabled}>
        <Plus />
      </Button>
    </div>
  )
}

function InlineAdd({ label, placeholder, onSubmit, onDone }: { label: string; placeholder: string; onSubmit: (v: string) => Promise<boolean>; onDone: () => void }) {
  const [v, setV] = useState('')
  const submit = async (e: FormEvent) => {
    e.preventDefault()
    if (await onSubmit(v.trim())) onDone()
  }
  return (
    <form onSubmit={submit} className="px-2 pb-1">
      <Input
        autoFocus
        aria-label={label}
        placeholder={placeholder}
        value={v}
        onChange={(e) => setV(e.target.value)}
        onBlur={() => !v && onDone()}
        onKeyDown={(e) => e.key === 'Escape' && onDone()}
        className="h-6 text-xs"
      />
    </form>
  )
}

export function Sidebar({
  project,
  stats,
  ns,
  target,
  onNs,
  onTarget,
  onSettings,
  onClose,
}: {
  project: ProjectInfo_Serialize
  stats: LocaleStats[] | null
  ns: string | null
  target: string
  onNs: (ns: string | null) => void
  onTarget: (loc: string) => void
  onSettings: () => void
  onClose: () => void
}) {
  const [adding, setAdding] = useState<'ns' | 'loc' | null>(null)
  const [removing, setRemoving] = useState<string | null>(null)
  const ro = project.read_only
  const total = project.namespaces.reduce((n, x) => n + (x.keys ?? 0), 0)
  const src = project.source_locale
  const byCode = new Map((stats ?? []).map((s) => [s.code, s]))
  const locales = [...project.locales].sort((a, b) => (a === src ? -1 : b === src ? 1 : a.localeCompare(b)))

  const item = (active: boolean) =>
    cn(
      'flex w-full items-center gap-2 rounded px-2 py-1 text-left text-[13px] hover:bg-accent',
      active && 'bg-selected font-medium hover:bg-selected',
    )

  return (
    <nav className="flex w-[220px] shrink-0 flex-col border-r bg-sidebar" aria-label="Project">
      <div className="flex items-center gap-1 border-b px-3 py-2">
        <div className="min-w-0 flex-1">
          <p className="truncate text-[13px] font-semibold" title={project.path}>
            {project.name}
          </p>
          <p className="truncate text-[11px] text-muted-foreground selectable" title={project.path}>
            {project.path}
          </p>
        </div>
        <Button size="iconSm" variant="ghost" aria-label="Close project" title="Close project" onClick={onClose}>
          <LogOut />
        </Button>
      </div>

      <div className="min-h-0 flex-1 overflow-y-auto pb-2">
        <Heading onAdd={() => setAdding('ns')} addLabel="Add namespace" disabled={ro}>
          Namespaces
        </Heading>
        <ul className="px-1">
          <li>
            <button className={item(ns === null)} onClick={() => onNs(null)} aria-current={ns === null}>
              <span className="flex-1 truncate">All namespaces</span>
              <span className="text-[11px] tabular-nums text-muted-foreground">{total.toLocaleString()}</span>
            </button>
          </li>
          {project.namespaces.map((n) => (
            <li key={n.id}>
              <button className={item(ns === n.id)} onClick={() => onNs(n.id)} aria-current={ns === n.id}>
                <span className="flex-1 truncate">{n.name}</span>
                <span className="text-[11px] tabular-nums text-muted-foreground">{(n.keys ?? 0).toLocaleString()}</span>
              </button>
            </li>
          ))}
        </ul>
        {adding === 'ns' && (
          <InlineAdd
            label="New namespace name"
            placeholder="Namespace name"
            onDone={() => setAdding(null)}
            onSubmit={async (v) => {
              if (!v) return false
              const id = await attempt(api.addNamespace(v))
              if (id) onNs(id)
              return id !== undefined
            }}
          />
        )}

        <Heading onAdd={() => setAdding('loc')} addLabel="Add locale" disabled={ro}>
          Locales
        </Heading>
        <ul className="px-1">
          {locales.map((code) => {
            const s = byCode.get(code)
            const t = s?.total ?? 0
            const filled = t ? Math.min(1, (s?.filled ?? 0) / t) : 0
            const reviewed = t ? Math.min(1, (s?.reviewed ?? 0) / t) : 0
            return (
              <li key={code} className="group relative">
                <button className={cn(item(code === target), 'flex-col items-stretch gap-1 py-1.5')} onClick={() => onTarget(code)} aria-current={code === target}>
                  <span className="flex items-center gap-1.5">
                    <span className="flex-1 truncate font-mono text-[12.5px]">
                      {code}
                      {code === src && <span className="ml-1.5 font-sans text-[11px] text-muted-foreground">source</span>}
                    </span>
                    <span className="text-[11px] tabular-nums text-muted-foreground group-hover:invisible">
                      {s ? `${Math.floor(filled * 100)}%` : '…'}
                    </span>
                  </span>
                  <span
                    className="relative block h-1 overflow-hidden rounded-full bg-muted"
                    role="progressbar"
                    aria-label={`${code} progress`}
                    aria-valuemin={0}
                    aria-valuemax={100}
                    aria-valuenow={Math.floor(filled * 100)}
                    aria-valuetext={s ? `${s.filled ?? 0} of ${t} translated, ${s.reviewed ?? 0} reviewed` : 'loading'}
                  >
                    <span className="absolute inset-y-0 left-0 bg-primary/45" style={{ width: `${filled * 100}%` }} />
                    <span className="absolute inset-y-0 left-0 bg-st-reviewed" style={{ width: `${reviewed * 100}%` }} />
                  </span>
                </button>
                {code !== src && !ro && (
                  <button
                    className="absolute right-1.5 top-1 rounded p-0.5 text-muted-foreground opacity-0 hover:bg-accent hover:text-foreground focus-visible:opacity-100 group-hover:opacity-100"
                    aria-label={`Remove locale ${code}`}
                    title={`Remove ${code}`}
                    onClick={() => setRemoving(code)}
                  >
                    <X className="size-3" />
                  </button>
                )}
              </li>
            )
          })}
        </ul>
        {adding === 'loc' && (
          <InlineAdd
            label="New locale code"
            placeholder="Locale code, e.g. fr or pt-BR"
            onDone={() => setAdding(null)}
            onSubmit={async (v) => {
              if (!LOCALE_RE.test(v)) {
                toast.error('Enter a locale code such as fr, de or pt-BR.')
                return false
              }
              const ok = (await attempt(api.setLocale(v, true))) !== undefined
              if (ok) onTarget(v)
              return ok
            }}
          />
        )}
      </div>

      <div className="border-t p-1">
        <button className={item(false)} onClick={onSettings}>
          <Settings className="size-3.5 text-muted-foreground" /> Settings
        </button>
      </div>

      <Confirm
        open={removing !== null}
        onOpenChange={(o) => !o && setRemoving(null)}
        title={`Remove locale ${removing}?`}
        description="The locale is removed from the project. Its translations stay in the history and come back if you add the locale again."
        confirmLabel="Remove locale"
        onConfirm={() => removing && attempt(api.setLocale(removing, false))}
      />
    </nav>
  )
}
