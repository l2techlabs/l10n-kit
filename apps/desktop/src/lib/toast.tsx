import { useSyncExternalStore } from 'react'
import { X } from 'lucide-react'
import { cn, errorMessage } from './utils'

type Toast = { id: number; text: string; tone: 'error' | 'info' }
let toasts: Toast[] = []
let nextId = 1
const subs = new Set<() => void>()
const notify = () => subs.forEach((f) => f())

function push(text: string, tone: Toast['tone']) {
  const id = nextId++
  toasts = [...toasts.slice(-3), { id, text, tone }]
  notify()
  setTimeout(() => dismiss(id), tone === 'error' ? 8000 : 3500)
}

function dismiss(id: number) {
  toasts = toasts.filter((t) => t.id !== id)
  notify()
}

export const toast = {
  info: (text: string) => push(text, 'info'),
  error: (e: unknown) => push(errorMessage(e), 'error'),
}

/** Runs a command and shows its error message as a toast. Returns undefined on failure. */
export async function attempt<T>(p: Promise<T>): Promise<T | undefined> {
  try {
    return await p
  } catch (e) {
    toast.error(e)
    return undefined
  }
}

export function Toaster() {
  const list = useSyncExternalStore(
    (f) => {
      subs.add(f)
      return () => subs.delete(f)
    },
    () => toasts,
  )
  return (
    <div className="pointer-events-none fixed bottom-3 right-3 z-[60] flex w-80 flex-col gap-2" role="status" aria-live="polite">
      {list.map((t) => (
        <div
          key={t.id}
          className={cn(
            'pointer-events-auto flex items-start gap-2 rounded-md border bg-background px-3 py-2 text-[13px] shadow-lg',
            t.tone === 'error' && 'border-st-missing/40 bg-st-missing-bg text-st-missing',
          )}
        >
          <p className="selectable min-w-0 flex-1 break-words">{t.text}</p>
          <button className="rounded p-0.5 opacity-70 hover:opacity-100" aria-label="Dismiss" onClick={() => dismiss(t.id)}>
            <X className="size-3.5" />
          </button>
        </div>
      ))}
    </div>
  )
}
