import { useCallback, useEffect, useState, type FormEvent } from 'react'
import { KeyRound, Plus, Trash2 } from 'lucide-react'
import type { AiPreset, AiProfile, AiProfileInfo } from '@/bindings'
import { api } from '@/lib/api'
import { attempt, toast } from '@/lib/toast'
import { cn } from '@/lib/utils'
import { Button } from '@/components/ui/button'
import { Field, Input, NativeSelect } from '@/components/ui/input'
import { Badge } from '@/components/ui/badge'
import { Confirm } from '@/components/ui/confirm'

export const PRESET_LABEL: Record<AiPreset, string> = {
  openai: 'OpenAI',
  openrouter: 'OpenRouter',
  ollama: 'Ollama',
  custom: 'Custom',
}

const PRESET_URL: Record<AiPreset, string> = {
  openai: 'https://api.openai.com/v1',
  openrouter: 'https://openrouter.ai/api/v1',
  ollama: 'http://localhost:11434/v1',
  custom: '',
}

const MODEL_PLACEHOLDER: Record<AiPreset, string> = {
  openai: 'gpt-4o-mini',
  openrouter: 'openai/gpt-4o-mini',
  ollama: 'llama3.1',
  custom: 'model name',
}

const emptyProfile = (): AiProfile => ({ id: '', name: '', preset: 'openai', base_url: '', model: '' })

export function AiProviders() {
  const [list, setList] = useState<AiProfileInfo[] | null>(null)
  const [editing, setEditing] = useState<AiProfile | null>(null)
  const [deleting, setDeleting] = useState<AiProfile | null>(null)

  const load = useCallback(async () => {
    const res = await attempt(api.aiProfiles())
    setList(res ?? [])
  }, [])

  useEffect(() => {
    load()
  }, [load])

  const current = editing?.id ? list?.find((p) => p.profile.id === editing.id) : undefined

  return (
    <div className="flex h-full min-h-0">
      <div className="flex w-64 shrink-0 flex-col border-r">
        <div className="flex items-center justify-between px-3 py-2">
          <h3 className="text-xs font-semibold uppercase tracking-wide text-muted-foreground">Providers</h3>
          <Button size="sm" variant="outline" onClick={() => setEditing(emptyProfile())}>
            <Plus /> Add
          </Button>
        </div>
        <ul className="min-h-0 flex-1 overflow-auto px-1.5 pb-2" aria-label="AI provider profiles">
          {list?.length === 0 && <li className="px-2 py-3 text-xs text-muted-foreground">No providers yet. Add one to translate with AI.</li>}
          {list?.map(({ profile, has_key }) => (
            <li key={profile.id}>
              <button
                className={cn(
                  'flex w-full flex-col items-start gap-0.5 rounded-md px-2 py-1.5 text-left hover:bg-accent',
                  editing?.id === profile.id && 'bg-selected hover:bg-selected',
                )}
                onClick={() => setEditing({ ...profile })}
              >
                <span className="flex w-full items-center gap-1.5">
                  <span className="truncate font-medium">{profile.name || PRESET_LABEL[profile.preset]}</span>
                  <span className="ml-auto">
                    {profile.preset === 'ollama' ? (
                      <Badge>No key needed</Badge>
                    ) : has_key ? (
                      <Badge tone="reviewed">Key set</Badge>
                    ) : (
                      <Badge tone="missing">No key</Badge>
                    )}
                  </span>
                </span>
                <span className="w-full truncate text-xs text-muted-foreground">
                  {PRESET_LABEL[profile.preset]} · {profile.model}
                </span>
              </button>
            </li>
          ))}
        </ul>
      </div>
      <div className="min-w-0 flex-1 overflow-auto p-4">
        {editing ? (
          <ProfileEditor
            key={editing.id || 'new'}
            profile={editing}
            hasKey={current?.has_key ?? false}
            onSaved={async (id, saved) => {
              await load()
              setEditing({ ...saved, id })
            }}
            onKeyChanged={load}
            onDelete={() => setDeleting(editing)}
            onCancel={() => setEditing(null)}
          />
        ) : (
          <p className="text-[13px] text-muted-foreground">Select a provider to edit it, or add a new one.</p>
        )}
      </div>
      <Confirm
        open={deleting != null}
        onOpenChange={(o) => !o && setDeleting(null)}
        title="Delete provider?"
        description={`"${deleting?.name}" and its stored API key will be removed from this computer.`}
        confirmLabel="Delete"
        onConfirm={async () => {
          if (!deleting) return
          const ok = await attempt(api.deleteAiProfile(deleting.id))
          if (ok !== undefined) {
            setEditing(null)
            await load()
          }
        }}
      />
    </div>
  )
}

function ProfileEditor({
  profile,
  hasKey,
  onSaved,
  onKeyChanged,
  onDelete,
  onCancel,
}: {
  profile: AiProfile
  hasKey: boolean
  onSaved: (id: string, saved: AiProfile) => void
  onKeyChanged: () => void
  onDelete: () => void
  onCancel: () => void
}) {
  const [form, setForm] = useState(profile)
  const [key, setKey] = useState('')
  const [busy, setBusy] = useState(false)
  const isNew = profile.id === ''
  const set = (patch: Partial<AiProfile>) => setForm((f) => ({ ...f, ...patch }))

  async function save(e: FormEvent) {
    e.preventDefault()
    setBusy(true)
    const body: AiProfile = { ...form, name: form.name.trim() || PRESET_LABEL[form.preset], model: form.model.trim() }
    const id = await attempt(api.saveAiProfile(body))
    setBusy(false)
    if (id !== undefined) {
      toast.info('Provider saved.')
      onSaved(id, body)
    }
  }

  async function saveKey() {
    setBusy(true)
    const ok = await attempt(api.setAiKey(profile.id, key))
    setBusy(false)
    if (ok !== undefined) {
      setKey('')
      toast.info('API key saved to the system keychain.')
      onKeyChanged()
    }
  }

  async function removeKey() {
    setBusy(true)
    const ok = await attempt(api.deleteAiKey(profile.id))
    setBusy(false)
    if (ok !== undefined) onKeyChanged()
  }

  return (
    <div className="flex max-w-md flex-col gap-5">
      <form className="flex flex-col gap-3" onSubmit={save}>
        <h3 className="text-sm font-semibold">{isNew ? 'New provider' : 'Edit provider'}</h3>
        <Field label="Name" htmlFor="ai-name">
          <Input id="ai-name" value={form.name} placeholder={PRESET_LABEL[form.preset]} onChange={(e) => set({ name: e.target.value })} />
        </Field>
        <Field
          label="Provider"
          htmlFor="ai-preset"
          hint={form.preset === 'custom' ? 'Any OpenAI-compatible chat completions endpoint.' : `Uses ${PRESET_URL[form.preset]}`}
        >
          <NativeSelect id="ai-preset" value={form.preset} onChange={(e) => set({ preset: e.target.value as AiPreset })}>
            {(Object.keys(PRESET_LABEL) as AiPreset[]).map((p) => (
              <option key={p} value={p}>
                {PRESET_LABEL[p]}
              </option>
            ))}
          </NativeSelect>
        </Field>
        <Field label="Model" htmlFor="ai-model" hint="Any model name the provider accepts.">
          <Input
            id="ai-model"
            value={form.model}
            placeholder={MODEL_PLACEHOLDER[form.preset]}
            onChange={(e) => set({ model: e.target.value })}
            required
          />
        </Field>
        {form.preset === 'custom' && (
          <Field label="Base URL" htmlFor="ai-url">
            <Input
              id="ai-url"
              value={form.base_url}
              placeholder="https://example.com/v1"
              onChange={(e) => set({ base_url: e.target.value })}
              required
            />
          </Field>
        )}
        <div className="flex gap-2">
          <Button type="submit" disabled={busy}>
            Save provider
          </Button>
          <Button variant="outline" onClick={onCancel}>
            Cancel
          </Button>
          {!isNew && (
            <Button variant="ghost" className="ml-auto text-st-missing" onClick={onDelete}>
              <Trash2 /> Delete
            </Button>
          )}
        </div>
      </form>

      {!isNew && (
        <section className="flex flex-col gap-2 border-t pt-4" aria-labelledby="ai-key-heading">
          <div className="flex items-center gap-2">
            <KeyRound className="size-3.5 text-muted-foreground" />
            <h3 id="ai-key-heading" className="text-sm font-semibold">
              API key
            </h3>
            {profile.preset === 'ollama' ? (
              <Badge>No key needed</Badge>
            ) : hasKey ? (
              <Badge tone="reviewed">Key set</Badge>
            ) : (
              <Badge tone="missing">No key</Badge>
            )}
          </div>
          <p className="text-xs text-muted-foreground">
            {profile.preset === 'ollama'
              ? 'Ollama runs locally and needs no key.'
              : 'Stored in the system keychain. L10nKit never shows it again.'}
          </p>
          <form
            className="flex items-end gap-2"
            onSubmit={(e) => {
              e.preventDefault()
              saveKey()
            }}
          >
            <Field label={hasKey ? 'Replace key' : 'Set key'} htmlFor="ai-key" className="flex-1">
              <Input
                id="ai-key"
                type="password"
                autoComplete="off"
                value={key}
                placeholder="Paste the API key"
                onChange={(e) => setKey(e.target.value)}
              />
            </Field>
            <Button type="submit" variant="outline" disabled={busy || !key.trim()}>
              Save key
            </Button>
          </form>
          {hasKey && (
            <div>
              <Button size="sm" variant="ghost" className="text-st-missing" disabled={busy} onClick={removeKey}>
                Remove key
              </Button>
            </div>
          )}
        </section>
      )}
    </div>
  )
}
