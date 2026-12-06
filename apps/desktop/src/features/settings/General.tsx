import { useState } from 'react'
import type { Update } from '@tauri-apps/plugin-updater'
import { api, isTauri } from '@/lib/api'
import { attempt, toast } from '@/lib/toast'
import { errorMessage } from '@/lib/utils'
import { Button } from '@/components/ui/button'
import { Field, Input } from '@/components/ui/input'

const NOT_CONFIGURED = 'Updates are not configured in this build.'

function updateError(e: unknown): string {
  const msg = errorMessage(e)
  return /not configured|not found|not allowed|unknown plugin|plugin.*updater|updater.*plugin/i.test(msg) ? NOT_CONFIGURED : msg
}

export function General({ author, version, onAuthorChanged }: { author: string | null; version: string; onAuthorChanged: (name: string) => void }) {
  const [name, setName] = useState(author ?? '')
  const [status, setStatus] = useState<string | null>(null)
  const [update, setUpdate] = useState<Update | null>(null)
  const [busy, setBusy] = useState(false)

  async function saveName() {
    const ok = await attempt(api.setAuthor(name))
    if (ok !== undefined) {
      onAuthorChanged(name.trim())
      toast.info('Name saved.')
    }
  }

  async function checkUpdates() {
    setUpdate(null)
    if (!isTauri) {
      setStatus(NOT_CONFIGURED)
      return
    }
    setBusy(true)
    setStatus('Checking for updates…')
    try {
      const { check } = await import('@tauri-apps/plugin-updater')
      const u = await check()
      if (u) {
        setUpdate(u)
        setStatus(`Version ${u.version} is available.`)
      } else {
        setStatus("You're on the latest version.")
      }
    } catch (e) {
      setStatus(updateError(e))
    } finally {
      setBusy(false)
    }
  }

  async function install() {
    if (!update) return
    setBusy(true)
    setStatus(`Downloading ${update.version}…`)
    try {
      await update.downloadAndInstall()
      setStatus('Installed. Restarting…')
      const { relaunch } = await import('@tauri-apps/plugin-process')
      await relaunch()
    } catch (e) {
      setStatus(updateError(e))
    } finally {
      setBusy(false)
    }
  }

  return (
    <div className="flex max-w-xl flex-col gap-6 p-4">
      <form
        className="flex items-end gap-2"
        onSubmit={(e) => {
          e.preventDefault()
          saveName()
        }}
      >
        <Field label="Your display name" htmlFor="set-author" hint="Shown next to your edits in history and conflicts." className="w-72">
          <Input id="set-author" value={name} maxLength={100} onChange={(e) => setName(e.target.value)} />
        </Field>
        <Button type="submit" variant="outline" className="mb-5" disabled={!name.trim() || name.trim() === author}>
          Save
        </Button>
      </form>

      <section className="flex flex-col gap-2 border-t pt-4" aria-labelledby="about-heading">
        <h3 id="about-heading" className="text-sm font-semibold">
          About
        </h3>
        <p className="text-[13px]">
          L10nKit <span className="selectable font-mono">{version}</span>
        </p>
        <div className="flex items-center gap-2">
          <Button variant="outline" disabled={busy} onClick={checkUpdates}>
            Check for updates
          </Button>
          {update && (
            <Button disabled={busy} onClick={install}>
              Download and install
            </Button>
          )}
        </div>
        {status && (
          <p className="selectable text-xs text-muted-foreground" role="status">
            {status}
          </p>
        )}
        <p className="pt-2 text-xs text-muted-foreground">
          L10nKit only connects to the AI provider you configure and to GitHub Releases (update checks). No telemetry.
        </p>
      </section>
    </div>
  )
}
