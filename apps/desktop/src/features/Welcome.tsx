import { useState } from 'react'
import { FolderOpen, FolderPlus, Settings } from 'lucide-react'
import type { AppInfo_Serialize, ProjectInfo_Serialize } from '@/bindings'
import { Button } from '@/components/ui/button'
import { Field, Input } from '@/components/ui/input'
import { api, pickFolder } from '@/lib/api'
import { errorMessage } from '@/lib/utils'
import { ErrorText } from './Feedback'
import { SettingsDialog } from './SettingsDialog'

export function Welcome({
  app,
  onOpened,
  onAuthorChanged,
}: {
  app: AppInfo_Serialize
  onOpened: (p: ProjectInfo_Serialize) => void
  onAuthorChanged: (name: string) => void
}) {
  const [parent, setParent] = useState('')
  const [name, setName] = useState('')
  const [source, setSource] = useState('en')
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const [settings, setSettings] = useState(false)

  const run = async (f: () => Promise<ProjectInfo_Serialize>) => {
    setBusy(true)
    setError(null)
    try {
      onOpened(await f())
    } catch (e) {
      setError(errorMessage(e))
    } finally {
      setBusy(false)
    }
  }

  const open = async () => {
    const path = await pickFolder('Open an L10nKit project (the .l10nkit folder)')
    if (path) run(() => api.openProject(path))
  }

  return (
    <div className="h-full overflow-auto bg-sidebar">
      <div className="mx-auto flex max-w-3xl flex-col gap-6 px-6 py-10">
        <header className="flex items-start justify-between">
          <div>
            <h1 className="text-lg font-semibold">L10nKit</h1>
            <p className="text-muted-foreground">Local-first localization for iOS, Android, Kotlin Multiplatform, Flutter, JSON and i18next.</p>
          </div>
          <Button variant="ghost" onClick={() => setSettings(true)}>
            <Settings /> Settings
          </Button>
        </header>

        {error && <ErrorText>{error}</ErrorText>}

        <div className="grid gap-4 md:grid-cols-2">
          <form
            className="flex flex-col gap-3 rounded-lg border bg-background p-4"
            onSubmit={(e) => {
              e.preventDefault()
              run(() => api.createProject(parent, name.trim(), source.trim()))
            }}
          >
            <h2 className="flex items-center gap-2 font-semibold">
              <FolderPlus className="size-4 text-muted-foreground" /> Create a project
            </h2>
            <Field label="Location" htmlFor="np-parent" hint="Pick a synced folder (Google Drive, Dropbox, OneDrive, Git) to share it.">
              <div className="flex gap-2">
                <Input id="np-parent" value={parent} onChange={(e) => setParent(e.target.value)} placeholder="Parent folder" className="font-mono text-[12px]" />
                <Button
                  variant="outline"
                  onClick={async () => {
                    const p = await pickFolder('Choose where to create the project', parent || undefined)
                    if (p) setParent(p)
                  }}
                >
                  Browse…
                </Button>
              </div>
            </Field>
            <Field label="Project name" htmlFor="np-name" hint={name.trim() ? `Creates ${name.trim()}.l10nkit` : undefined}>
              <Input id="np-name" value={name} onChange={(e) => setName(e.target.value)} placeholder="MyApp" />
            </Field>
            <Field label="Source locale" htmlFor="np-src">
              <Input id="np-src" value={source} onChange={(e) => setSource(e.target.value)} className="w-32 font-mono" placeholder="en" />
            </Field>
            <Button type="submit" disabled={busy || !parent.trim() || !name.trim() || !source.trim()} className="self-start">
              Create project
            </Button>
          </form>

          <div className="flex flex-col gap-3 rounded-lg border bg-background p-4">
            <h2 className="flex items-center gap-2 font-semibold">
              <FolderOpen className="size-4 text-muted-foreground" /> Open a project
            </h2>
            <Button variant="outline" className="self-start" onClick={open} disabled={busy}>
              Open project folder…
            </Button>
            <div>
              <h3 className="mb-1 text-xs font-medium text-muted-foreground">Recent</h3>
              {app.recent.length ? (
                <ul className="-mx-1 flex flex-col">
                  {app.recent.map((r) => (
                    <li key={r.path}>
                      <button
                        className="w-full rounded px-1.5 py-1 text-left hover:bg-accent disabled:opacity-50"
                        onClick={() => run(() => api.openProject(r.path))}
                        disabled={busy}
                      >
                        <span className="block truncate font-medium">{r.name}</span>
                        <span className="block truncate text-[11.5px] text-muted-foreground">{r.path}</span>
                      </button>
                    </li>
                  ))}
                </ul>
              ) : (
                <p className="text-xs text-muted-foreground">No recent projects.</p>
              )}
            </div>
          </div>
        </div>
      </div>
      <SettingsDialog
        open={settings}
        onOpenChange={setSettings}
        tab="general"
        project={null}
        author={app.author}
        version={app.version}
        onAuthorChanged={onAuthorChanged}
      />
    </div>
  )
}
