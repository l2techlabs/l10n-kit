import { useCallback, useEffect, useState } from 'react'
import type { AppInfo_Serialize, ProjectInfo_Serialize } from '@/bindings'
import { Button } from '@/components/ui/button'
import { api } from '@/lib/api'
import { Toaster } from '@/lib/toast'
import { errorMessage } from '@/lib/utils'
import { FirstRun } from '@/features/FirstRun'
import { Welcome } from '@/features/Welcome'
import { Workspace } from '@/features/Workspace'

export default function App() {
  const [app, setApp] = useState<AppInfo_Serialize | null>(null)
  const [project, setProject] = useState<ProjectInfo_Serialize | null>(null)
  const [error, setError] = useState<string | null>(null)

  const load = useCallback(async () => {
    setError(null)
    try {
      const [info, p] = await Promise.all([api.appInfo(), api.projectInfo()])
      setApp(info)
      setProject(p)
    } catch (e) {
      setError(errorMessage(e))
    }
  }, [])
  useEffect(() => {
    load()
  }, [load])

  const setAuthor = (name: string) => setApp((a) => (a ? { ...a, author: name } : a))

  let body
  if (!app) {
    body = (
      <div className="grid h-full place-items-center text-muted-foreground">
        <div className="flex flex-col items-center gap-2">
          <p className="font-semibold text-foreground">L10nKit</p>
          {error ? (
            <>
              <p className="selectable max-w-md text-center">{error}</p>
              <Button variant="outline" onClick={load}>
                Try again
              </Button>
            </>
          ) : (
            <p>Loading…</p>
          )}
        </div>
      </div>
    )
  } else if (!app.author) {
    body = <FirstRun onDone={setAuthor} />
  } else if (!project) {
    body = <Welcome app={app} onOpened={setProject} onAuthorChanged={setAuthor} />
  } else {
    body = (
      <Workspace
        key={project.id}
        initial={project}
        author={app.author}
        version={app.version}
        onAuthorChanged={setAuthor}
        onClosed={async () => {
          setProject(null)
          // Refresh the recent list.
          setApp(await api.appInfo().catch(() => app))
        }}
      />
    )
  }
  return (
    <>
      {body}
      <Toaster />
    </>
  )
}
