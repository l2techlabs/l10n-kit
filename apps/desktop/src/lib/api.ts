/**
 * The single entry point to the Rust side. Inside Tauri it is the generated `commands` object and the
 * real event bus; in a plain browser (`npx vite`) it is an in-memory mock so the UI can be previewed.
 */
import { commands as tauriCommands } from '@/bindings'
import type { AiDone, AiProgress, SyncStatus } from '@/bindings'

export type Commands = typeof tauriCommands

export type EventMap = {
  'project-changed': null
  'sync-status': SyncStatus
  'ai-progress': AiProgress
  'ai-done': AiDone
}
export type EventName = keyof EventMap
type Listen = <E extends EventName>(event: E, cb: (payload: EventMap[E]) => void) => Promise<() => void>

export const isTauri = typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window

let impl: Commands = tauriCommands
let listenImpl: Listen = async (event, cb) => {
  const { listen } = await import('@tauri-apps/api/event')
  return listen(event, (e) => cb(e.payload as never))
}
let pickImpl: (title: string, defaultPath?: string) => Promise<string | null> = async (title, defaultPath) => {
  const { open } = await import('@tauri-apps/plugin-dialog')
  const res = await open({ directory: true, multiple: false, title, defaultPath: defaultPath || undefined })
  return typeof res === 'string' ? res : null
}
type PickFile = (title: string, extensions: string[], defaultPath?: string) => Promise<string | null>
let pickFileImpl: PickFile = async (title, extensions, defaultPath) => {
  const { open } = await import('@tauri-apps/plugin-dialog')
  const res = await open({
    directory: false,
    multiple: false,
    title,
    defaultPath: defaultPath || undefined,
    filters: [{ name: extensions.map((e) => `.${e}`).join(', '), extensions }],
  })
  return typeof res === 'string' ? res : null
}

/** Calls go through this proxy so tests and the browser preview can swap the implementation. */
export const api: Commands = new Proxy({} as Commands, {
  get: (_t, prop) => impl[prop as keyof Commands],
})

export function on<E extends EventName>(event: E, cb: (payload: EventMap[E]) => void): () => void {
  let unlisten: (() => void) | null = null
  let stopped = false
  listenImpl(event, cb).then((u) => {
    if (stopped) u()
    else unlisten = u
  })
  return () => {
    stopped = true
    unlisten?.()
  }
}

export function pickFolder(title: string, defaultPath?: string): Promise<string | null> {
  return pickImpl(title, defaultPath)
}

/** Opens a file picker limited to `extensions` (without dots). */
export function pickFile(title: string, extensions: string[], defaultPath?: string): Promise<string | null> {
  return pickFileImpl(title, extensions, defaultPath)
}

/** Replaces the backend (browser preview and tests). */
export function setBackend(b: {
  commands: Commands
  listen: (event: string, cb: (payload: unknown) => void) => () => void
  pickFolder?: (title: string, defaultPath?: string) => Promise<string | null>
  pickFile?: PickFile
}) {
  impl = b.commands
  listenImpl = async (event, cb) => b.listen(event, cb as (p: unknown) => void)
  if (b.pickFolder) pickImpl = b.pickFolder
  if (b.pickFile) pickFileImpl = b.pickFile
}

/** Outside Tauri, load the in-memory mock (code-split, never loaded in the app). */
export async function initBackend() {
  if (isTauri) return
  const { createMockBackend } = await import('@/mock/backend')
  setBackend(createMockBackend())
}
