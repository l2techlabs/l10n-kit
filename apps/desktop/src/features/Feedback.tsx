import type { ReactNode } from 'react'
import { AlertTriangle } from 'lucide-react'

export function ErrorText({ children }: { children: ReactNode }) {
  return (
    <p role="alert" className="selectable flex items-start gap-1.5 rounded border border-st-missing/40 bg-st-missing-bg px-2 py-1.5 text-[12.5px] text-st-missing">
      <AlertTriangle className="mt-0.5 size-3.5 shrink-0" />
      <span>{children}</span>
    </p>
  )
}

export function Warnings({ warnings }: { warnings: { namespace: string; key?: string | null; locale?: string | null; kind: string; message: string }[] }) {
  if (!warnings.length) return null
  return (
    <details className="rounded border" open={warnings.length <= 8}>
      <summary className="cursor-default px-2 py-1.5 text-[12.5px] font-medium text-st-outdated">
        {warnings.length} warning{warnings.length === 1 ? '' : 's'}
      </summary>
      <ul className="selectable max-h-48 overflow-auto border-t text-[12px]">
        {warnings.map((w, i) => (
          <li key={i} className="flex gap-2 border-b px-2 py-1 last:border-b-0">
            <span className="shrink-0 rounded bg-muted px-1 font-mono text-[10.5px] leading-4 text-muted-foreground">{w.kind}</span>
            <span className="min-w-0">
              <span className="text-muted-foreground">
                {[w.namespace, w.key, w.locale].filter(Boolean).join(' · ')}
                {' — '}
              </span>
              {w.message}
            </span>
          </li>
        ))}
      </ul>
    </details>
  )
}
