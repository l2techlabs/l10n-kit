import { useCallback, useEffect, useRef, useState } from 'react'
import type { AiDone_Serialize, AiProgress, TranslateArgs_Deserialize } from '@/bindings'
import { api, on } from '@/lib/api'

export type AiRunState = {
  run: string | null
  locale: string
  progress: AiProgress | null
  done: AiDone_Serialize | null
  running: boolean
}

const idle: AiRunState = { run: null, locale: '', progress: null, done: null, running: false }

/** One AI translate run at a time. Events are buffered by run id, so early events are never lost. */
export function useAiRun() {
  const [state, setState] = useState<AiRunState>(idle)
  const runRef = useRef<string | null>(null)
  const early = useRef(new Map<string, { progress?: AiProgress; done?: AiDone_Serialize }>())

  useEffect(() => {
    const offP = on('ai-progress', (p) => {
      if (p.run === runRef.current) setState((s) => ({ ...s, progress: p }))
      else early.current.set(p.run, { ...early.current.get(p.run), progress: p })
    })
    const offD = on('ai-done', (d) => {
      const done = { ...d, error: d.error ?? null } as AiDone_Serialize
      if (d.run === runRef.current) setState((s) => ({ ...s, done, running: false }))
      else early.current.set(d.run, { ...early.current.get(d.run), done })
    })
    return () => {
      offP()
      offD()
    }
  }, [])

  const start = useCallback(async (args: TranslateArgs_Deserialize) => {
    setState({ ...idle, locale: args.locale, running: true })
    try {
      const run = await api.aiTranslate(args)
      runRef.current = run
      const buffered = early.current.get(run)
      early.current.clear()
      setState((s) => ({
        ...s,
        run,
        progress: buffered?.progress ?? s.progress,
        done: buffered?.done ?? null,
        running: !buffered?.done,
      }))
    } catch (e) {
      setState(idle)
      throw e
    }
  }, [])

  const cancel = useCallback(async () => {
    if (runRef.current) await api.aiCancel(runRef.current)
  }, [])

  const reset = useCallback(() => {
    runRef.current = null
    setState(idle)
  }, [])

  return { state, start, cancel, reset }
}
