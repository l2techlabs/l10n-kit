import { useEffect, useState } from 'react'
import { AlertTriangle, CheckCircle2, CloudUpload, Lock, RefreshCw } from 'lucide-react'
import type { SyncStatus_Serialize } from '@/bindings'
import { Badge } from '@/components/ui/badge'
import { api, on } from '@/lib/api'
import { attempt } from '@/lib/toast'
import { cn, formatAgo } from '@/lib/utils'

export function SyncIndicator({ shared }: { shared: boolean }) {
  const [s, setS] = useState<SyncStatus_Serialize | null>(null)
  const [, tick] = useState(0)
  useEffect(() => on('sync-status', (p) => setS(p as SyncStatus_Serialize)), [])
  useEffect(() => {
    const t = setInterval(() => tick((x) => x + 1), 15000)
    return () => clearInterval(t)
  }, [])

  let icon = <CheckCircle2 className="text-st-reviewed" />
  let text = s ? `Synced ${formatAgo(s.last_scan)}` : 'Waiting for first sync'
  let tone = ''
  if (s?.error) {
    icon = <AlertTriangle className="text-st-missing" />
    text = 'Sync error'
    tone = 'text-st-missing'
  } else if (s?.read_only) {
    icon = <Lock />
    text = 'Read-only'
  } else if (s?.pending) {
    icon = <CloudUpload />
    text = 'Saving edits…'
  } else if (s && s.incomplete > 0) {
    icon = <RefreshCw />
    text = `${s.incomplete} file${s.incomplete === 1 ? '' : 's'} still syncing`
  }
  const details = [
    s?.error,
    s?.invalid_files.length ? `Unreadable files: ${s.invalid_files.join(', ')}` : null,
    s?.last_scan ? `Last scan ${new Date(s.last_scan).toLocaleTimeString()}` : null,
    'Click to sync now.',
  ]
    .filter(Boolean)
    .join('\n')

  return (
    <div className="flex items-center gap-1.5">
      {shared && (
        <Badge tone="outdated" title="More than one device writes to this project folder. Team sync is experimental in this version.">
          Team sync · Experimental
        </Badge>
      )}
      <button
        className={cn(
          'flex h-7 items-center gap-1.5 rounded-md px-2 text-[12px] text-muted-foreground hover:bg-accent [&_svg]:size-3.5',
          tone,
        )}
        title={details}
        aria-label={`${text}. Sync now`}
        onClick={async () => {
          const r = await attempt(api.syncNow())
          if (r) setS(r)
        }}
      >
        {icon}
        <span className="max-w-40 truncate">{text}</span>
      </button>
    </div>
  )
}
