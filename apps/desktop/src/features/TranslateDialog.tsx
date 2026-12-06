import { useEffect, useState } from 'react'
import { CheckCircle2, Settings } from 'lucide-react'
import type { AiProfileInfo, ProjectInfo_Serialize } from '@/bindings'
import { Button } from '@/components/ui/button'
import { Dialog, DialogBody, DialogContent, DialogFooter } from '@/components/ui/dialog'
import { Field, NativeSelect } from '@/components/ui/input'
import { api } from '@/lib/api'
import { errorMessage } from '@/lib/utils'
import { ErrorText } from './Feedback'
import { PRESET_LABEL } from './settings/AiProviders'
import type { useAiRun } from './useAiRun'

const LAST_PROFILE = 'l10nkit.lastAiProfile'

type Props = {
  open: boolean
  onOpenChange: (o: boolean) => void
  project: ProjectInfo_Serialize
  ns: string | null
  nsName: string | null
  target: string
  selectedKeys: string[]
  ai: ReturnType<typeof useAiRun>
  onOpenSettings: () => void
  onShowDrafts: () => void
}

export function TranslateDialog(props: Props) {
  return (
    <Dialog open={props.open} onOpenChange={props.onOpenChange}>
      <DialogContent title="Translate with AI" description="Results arrive as AI drafts for you to review. Nothing is marked reviewed automatically.">
        {props.open && <TranslateFlow {...props} />}
      </DialogContent>
    </Dialog>
  )
}

function TranslateFlow({ project, ns, nsName, target, selectedKeys, ai, onOpenChange, onOpenSettings, onShowDrafts }: Props) {
  const [profiles, setProfiles] = useState<AiProfileInfo[] | null>(null)
  const [profile, setProfile] = useState('')
  const targets = project.locales.filter((l) => l !== project.source_locale)
  const [locale, setLocale] = useState(targets.includes(target) ? target : (targets[0] ?? ''))
  const [scope, setScope] = useState<'missing' | 'selection'>('missing')
  const [error, setError] = useState<string | null>(null)
  const { state } = ai

  useEffect(() => {
    api.aiProfiles().then(
      (list) => {
        setProfiles(list)
        let last = ''
        try {
          last = localStorage.getItem(LAST_PROFILE) ?? ''
        } catch {}
        setProfile(list.find((p) => p.profile.id === last)?.profile.id ?? list[0]?.profile.id ?? '')
      },
      (e) => setError(errorMessage(e)),
    )
  }, [])

  const start = async () => {
    setError(null)
    try {
      localStorage.setItem(LAST_PROFILE, profile)
    } catch {}
    try {
      await ai.start({
        profile,
        locale,
        keys: scope === 'selection' ? selectedKeys : null,
        ns: scope === 'missing' ? ns : null,
      })
    } catch (e) {
      setError(errorMessage(e))
    }
  }

  // A run is going on or has finished: show its progress or summary.
  if (state.running || state.done) {
    const p = state.progress
    const pct = p && p.total ? Math.round(((p.done + p.failed) / p.total) * 100) : 0
    const d = state.done
    return (
      <>
        <DialogBody>
          {!d ? (
            <>
              <p>
                Translating into <span className="font-mono">{state.locale}</span>…
              </p>
              <div
                className="h-2 overflow-hidden rounded-full bg-muted"
                role="progressbar"
                aria-label="Translation progress"
                aria-valuemin={0}
                aria-valuemax={100}
                aria-valuenow={pct}
              >
                <div className="h-full bg-primary transition-[width]" style={{ width: `${pct}%` }} />
              </div>
              <p className="text-xs tabular-nums text-muted-foreground">
                {p ? `${p.done} of ${p.total} done${p.failed ? `, ${p.failed} failed` : ''}` : 'Preparing…'}
              </p>
            </>
          ) : (
            <>
              <div className="flex items-start gap-2">
                <CheckCircle2 className="mt-0.5 size-4 text-st-reviewed" />
                <div>
                  <p className="font-medium">{d.cancelled ? 'Translation cancelled' : 'Translation finished'}</p>
                  <p className="text-muted-foreground">
                    {d.written} string{d.written === 1 ? '' : 's'} written as AI drafts
                    {d.failed.length ? `, ${d.failed.length} failed` : ''}.
                  </p>
                </div>
              </div>
              {d.error && <ErrorText>{d.error}</ErrorText>}
              {d.failed.length > 0 && (
                <div className="rounded border">
                  <p className="border-b bg-panel px-2 py-1 text-xs font-medium text-muted-foreground">Not translated (left missing)</p>
                  <ul className="selectable max-h-48 overflow-auto text-[12px]">
                    {d.failed.map((f) => (
                      <li key={f.key} className="border-b px-2 py-1 last:border-b-0">
                        <span className="font-mono">{f.name}</span>
                        <span className="text-muted-foreground"> — {f.reason}</span>
                      </li>
                    ))}
                  </ul>
                </div>
              )}
            </>
          )}
        </DialogBody>
        <DialogFooter>
          {!d ? (
            <>
              <span className="mr-auto text-xs text-muted-foreground">You can close this window; the run continues.</span>
              <Button variant="outline" onClick={() => ai.cancel().catch((e) => setError(errorMessage(e)))}>
                Cancel run
              </Button>
              <Button variant="ghost" onClick={() => onOpenChange(false)}>
                Hide
              </Button>
            </>
          ) : (
            <>
              {d.written > 0 && (
                <Button
                  variant="outline"
                  className="mr-auto"
                  onClick={() => {
                    onShowDrafts()
                    ai.reset()
                    onOpenChange(false)
                  }}
                >
                  Review AI drafts
                </Button>
              )}
              <Button variant="ghost" onClick={ai.reset}>
                New run
              </Button>
              <Button
                onClick={() => {
                  ai.reset()
                  onOpenChange(false)
                }}
              >
                Done
              </Button>
            </>
          )}
        </DialogFooter>
      </>
    )
  }

  if (profiles && profiles.length === 0) {
    return (
      <>
        <DialogBody>
          <p>No AI provider is set up yet. Add one (OpenAI, OpenRouter, Ollama or any OpenAI-compatible server) with your own key.</p>
        </DialogBody>
        <DialogFooter>
          <Button variant="outline" onClick={() => onOpenChange(false)}>
            Cancel
          </Button>
          <Button onClick={onOpenSettings}>
            <Settings /> Open AI settings
          </Button>
        </DialogFooter>
      </>
    )
  }

  const chosen = profiles?.find((p) => p.profile.id === profile)
  const needsKey = chosen && !chosen.has_key && (chosen.profile.preset === 'openai' || chosen.profile.preset === 'openrouter')

  return (
    <>
      <DialogBody>
        <Field label="AI provider" htmlFor="tr-profile">
          <div className="flex gap-2">
            <NativeSelect id="tr-profile" value={profile} onChange={(e) => setProfile(e.target.value)} disabled={!profiles}>
              {profiles?.map((p) => (
                <option key={p.profile.id} value={p.profile.id}>
                  {p.profile.name || PRESET_LABEL[p.profile.preset]} · {p.profile.model}
                </option>
              ))}
            </NativeSelect>
            <Button variant="ghost" size="icon" aria-label="AI settings" title="AI settings" onClick={onOpenSettings}>
              <Settings />
            </Button>
          </div>
        </Field>
        {needsKey && <ErrorText>This provider has no API key yet. Add one in AI settings.</ErrorText>}
        <Field label="Target locale" htmlFor="tr-locale">
          <NativeSelect id="tr-locale" value={locale} onChange={(e) => setLocale(e.target.value)}>
            {targets.map((l) => (
              <option key={l} value={l}>
                {l}
              </option>
            ))}
          </NativeSelect>
        </Field>
        {targets.length === 0 && <p className="text-xs text-muted-foreground">Add a target locale first.</p>}
        <fieldset className="flex flex-col gap-1.5">
          <legend className="mb-1 text-xs font-medium text-muted-foreground">What to translate</legend>
          <label className="flex items-center gap-2">
            <input type="radio" name="tr-scope" checked={scope === 'missing'} onChange={() => setScope('missing')} className="accent-[var(--primary)]" />
            All missing strings in {nsName ? <>namespace “{nsName}”</> : 'all namespaces'}
          </label>
          <label className="flex items-center gap-2">
            <input
              type="radio"
              name="tr-scope"
              checked={scope === 'selection'}
              disabled={selectedKeys.length === 0}
              onChange={() => setScope('selection')}
              className="accent-[var(--primary)]"
            />
            <span className={selectedKeys.length === 0 ? 'text-muted-foreground' : ''}>
              Selected rows ({selectedKeys.length}){selectedKeys.length === 0 && ' — select rows in the table first'}
            </span>
          </label>
        </fieldset>
        {error && <ErrorText>{error}</ErrorText>}
      </DialogBody>
      <DialogFooter>
        <Button variant="outline" onClick={() => onOpenChange(false)}>
          Cancel
        </Button>
        <Button onClick={start} disabled={!profile || !locale || needsKey || (scope === 'selection' && selectedKeys.length === 0)}>
          Translate
        </Button>
      </DialogFooter>
    </>
  )
}
