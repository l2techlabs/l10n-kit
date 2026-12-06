import { useState } from 'react'
import type { ProjectInfo_Serialize } from '@/bindings'
import { api } from '@/lib/api'
import { attempt, toast } from '@/lib/toast'
import { Button } from '@/components/ui/button'
import { Field, Input, Textarea } from '@/components/ui/input'

export function ProjectSettings({ project }: { project: ProjectInfo_Serialize }) {
  const [source, setSource] = useState(project.source_locale ?? '')
  const [instructions, setInstructions] = useState(project.ai_instructions)
  const [busy, setBusy] = useState(false)

  async function save(name: 'source_locale' | 'ai_instructions', value: string, done: string) {
    setBusy(true)
    const ok = await attempt(api.setProjectSetting(name, value))
    setBusy(false)
    if (ok !== undefined) toast.info(done)
  }

  return (
    <div className="flex max-w-xl flex-col gap-5 p-4">
      <div className="flex flex-col gap-1">
        <span className="text-xs font-medium text-muted-foreground">Project folder</span>
        <p className="selectable break-all font-mono text-xs">{project.path}</p>
        <p className="text-xs text-muted-foreground">These settings are shared with everyone who syncs this folder.</p>
      </div>

      <form
        className="flex items-end gap-2"
        onSubmit={(e) => {
          e.preventDefault()
          save('source_locale', source.trim(), 'Source locale saved.')
        }}
      >
        <Field label="Source locale" htmlFor="set-source" hint="The language you write strings in, for example en or pt-BR." className="w-60">
          <Input id="set-source" value={source} onChange={(e) => setSource(e.target.value)} placeholder="en" />
        </Field>
        <Button type="submit" variant="outline" className="mb-5" disabled={busy || !source.trim() || source.trim() === project.source_locale}>
          Save
        </Button>
      </form>

      <form
        className="flex flex-col gap-2"
        onSubmit={(e) => {
          e.preventDefault()
          save('ai_instructions', instructions, 'AI instructions saved.')
        }}
      >
        <Field
          label="AI instructions"
          htmlFor="set-ai"
          hint="Sent with every AI translation request: tone, audience, terms to keep, length limits."
        >
          <Textarea
            id="set-ai"
            rows={7}
            value={instructions}
            onChange={(e) => setInstructions(e.target.value)}
            placeholder="Friendly, informal tone. Keep button labels short."
          />
        </Field>
        <div>
          <Button type="submit" variant="outline" disabled={busy || instructions === project.ai_instructions}>
            Save instructions
          </Button>
        </div>
      </form>
    </div>
  )
}
