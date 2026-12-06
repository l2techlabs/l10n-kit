import { useCallback, useEffect, useMemo, useRef, useState, type KeyboardEvent } from 'react'
import { Lock } from 'lucide-react'
import type {
  CellInfo_Serialize,
  Filter,
  KeyDetail_Serialize,
  LocaleStats,
  Platform,
  ProjectInfo_Serialize,
  Row_Serialize,
  Sort,
} from '@/bindings'
import type { CommitAction } from '@/editor/CellEditor'
import { api, on } from '@/lib/api'
import { attempt, toast } from '@/lib/toast'
import { errorMessage } from '@/lib/utils'
import { isRaw, type Value } from '@/lib/values'
import type { EditSession, EditorPanelHandle } from './EditorPanel'
import { ExportDialog } from './ExportDialog'
import { ImportDialog } from './ImportDialog'
import { Inspector } from './Inspector'
import { NewKeyDialog } from './NewKeyDialog'
import { RowsTable, ROW_HEIGHT } from './RowsTable'
import { SettingsDialog, type SettingsTab } from './SettingsDialog'
import { Sidebar } from './Sidebar'
import { Toolbar } from './Toolbar'
import { TranslateDialog } from './TranslateDialog'
import { useAiRun } from './useAiRun'
import { useRows } from './useRows'

function defaultTarget(p: ProjectInfo_Serialize): string {
  return p.locales.find((l) => l !== p.source_locale) ?? p.source_locale ?? p.locales[0] ?? ''
}

const isTypingTarget = (el: EventTarget | null) =>
  el instanceof HTMLElement && (el.isContentEditable || ['INPUT', 'TEXTAREA', 'SELECT'].includes(el.tagName))

export function Workspace({
  initial,
  author,
  version,
  onAuthorChanged,
  onClosed,
}: {
  initial: ProjectInfo_Serialize
  author: string | null
  version: string
  onAuthorChanged: (name: string) => void
  onClosed: () => void
}) {
  const [project, setProject] = useState(initial)
  const [stats, setStats] = useState<LocaleStats[] | null>(null)
  const [ns, setNs] = useState<string | null>(null)
  const [target, setTarget] = useState(() => defaultTarget(initial))
  const [filters, setFilters] = useState<Filter[]>([])
  const [searchInput, setSearchInput] = useState('')
  const [search, setSearch] = useState('')
  const [sort, setSort] = useState<Sort>('position')
  const [selIndex, setSelIndex] = useState(-1)
  const [selKey, setSelKey] = useState<string | null>(null)
  const [multi, setMulti] = useState<Set<string>>(new Set())
  const [anchor, setAnchor] = useState(-1)
  const [scrollNonce, setScrollNonce] = useState(0)
  const [detail, setDetail] = useState<KeyDetail_Serialize | null>(null)
  const [session, setSession] = useState<EditSession | null>(null)
  const [plurals, setPlurals] = useState<Record<string, string[]>>({})
  const [dialog, setDialog] = useState<null | 'import' | 'export' | 'translate' | 'settings' | 'newkey'>(null)
  const [settingsTab, setSettingsTab] = useState<SettingsTab>('ai')
  const [importPreset, setImportPreset] = useState<{ platform: Platform; folder: string } | null>(null)
  const searchRef = useRef<HTMLInputElement>(null)
  const editorRef = useRef<EditorPanelHandle>(null)
  const ai = useAiRun()
  const src = project.source_locale ?? ''

  // Debounced search.
  useEffect(() => {
    const t = setTimeout(() => setSearch(searchInput), 150)
    return () => clearTimeout(t)
  }, [searchInput])

  const rows = useRows({ ns, target, filters, search, sort })

  // ---------------------------------------------------------------- data refresh
  const refreshInfo = useCallback(async () => {
    try {
      const p = await api.projectInfo()
      if (!p) return onClosed()
      setProject(p)
    } catch (e) {
      toast.error(e)
    }
  }, [onClosed])

  // Locale stats can take seconds on huge projects: load lazily, one request at a time, never blocking.
  const statsBusy = useRef(false)
  const statsAgain = useRef(false)
  const loadStats = useCallback(async () => {
    if (statsBusy.current) {
      statsAgain.current = true
      return
    }
    statsBusy.current = true
    try {
      setStats(await api.localeStats())
    } catch (e) {
      toast.error(e)
    } finally {
      statsBusy.current = false
      if (statsAgain.current) {
        statsAgain.current = false
        setTimeout(loadStats, 0)
      }
    }
  }, [])
  useEffect(() => {
    const t = setTimeout(loadStats, 50)
    return () => clearTimeout(t)
  }, [loadStats])

  const detailReq = useRef(0)
  const loadDetail = useCallback(async (key: string | null) => {
    const req = ++detailReq.current
    if (!key) return setDetail(null)
    try {
      const d = await api.keyDetail(key)
      if (req === detailReq.current) setDetail(d)
    } catch (e) {
      if (req === detailReq.current) toast.error(e)
    }
  }, [])
  useEffect(() => {
    const t = setTimeout(() => loadDetail(selKey), 60)
    return () => clearTimeout(t)
  }, [selKey, loadDetail])

  // project-changed: refetch visible rows, project info, the open key; stats a little later.
  const latest = useRef({ rows, refreshInfo, loadDetail, selKey, loadStats })
  useEffect(() => {
    latest.current = { rows, refreshInfo, loadDetail, selKey, loadStats }
  })
  useEffect(() => {
    let statsTimer: ReturnType<typeof setTimeout> | undefined
    const off = on('project-changed', () => {
      const l = latest.current
      l.rows.invalidate()
      l.refreshInfo()
      l.loadDetail(l.selKey)
      clearTimeout(statsTimer)
      statsTimer = setTimeout(() => latest.current.loadStats(), 800)
    })
    return () => {
      off()
      clearTimeout(statsTimer)
    }
  }, [])

  // Plural categories for every project locale (used by the plural editor).
  useEffect(() => {
    const missing = project.locales.filter((l) => !plurals[l])
    if (!missing.length) return
    api.pluralCategories(missing).then(
      (list) => setPlurals((p) => ({ ...p, ...Object.fromEntries(list.map((x) => [x.locale, x.categories])) })),
      (e) => toast.error(e),
    )
  }, [project.locales, plurals])
  const categories = useCallback((loc: string) => plurals[loc] ?? ['one', 'other'], [plurals])

  // The target locale was removed: fall back.
  useEffect(() => {
    if (!project.locales.includes(target)) setTarget(defaultTarget(project))
  }, [project, target])
  useEffect(() => {
    if (ns && !project.namespaces.some((n) => n.id === ns)) setNs(null)
  }, [project, ns])

  // After a refetch the selected key may sit at another index (filters): follow it.
  useEffect(() => {
    if (!selKey || selIndex < 0) return
    if (rows.row(selIndex)?.key === selKey) return
    for (let d = 1; d <= 400; d++) {
      for (const i of [selIndex - d, selIndex + d]) {
        if (i >= 0 && rows.row(i)?.key === selKey) {
          setSelIndex(i)
          return
        }
      }
    }
  }, [rows, selKey, selIndex])

  // A different query: clear the selection.
  const querySig = JSON.stringify([ns, target, filters, search, sort])
  const lastSig = useRef(querySig)
  useEffect(() => {
    if (lastSig.current === querySig) return
    lastSig.current = querySig
    setSelIndex(-1)
    setMulti(new Set())
    setAnchor(-1)
  }, [querySig])

  // ---------------------------------------------------------------- selection & editing
  const sessionFromRow = useCallback(
    (row: Row_Serialize, loc = target): EditSession => ({
      key: row.key,
      name: row.name,
      loc,
      value: row.target ?? null,
      source: row.source ?? null,
      status: row.status ?? null,
      isSource: loc === src,
      nonce: Date.now(),
    }),
    [target, src],
  )

  /** Saves the open editor if it has unsaved changes (used before switching rows). */
  const saveIfDirty = useCallback(async () => {
    const s = session
    const cur = editorRef.current?.current()
    if (!s || !cur?.dirty || project.read_only) return
    await attempt(api.editCell(s.key, s.loc, cur.value, 'translated'))
  }, [session, project.read_only])

  const select = useCallback(
    (i: number, opts: { edit?: boolean; scroll?: boolean; skipSave?: boolean } = {}) => {
      const total = rows.total
      if (total === 0) return
      const idx = Math.max(0, Math.min(total - 1, i))
      const row = rows.row(idx)
      setSelIndex(idx)
      setAnchor(idx)
      if (opts.scroll !== false) setScrollNonce((n) => n + 1)
      if (row) {
        setSelKey(row.key)
        setMulti(new Set([row.key]))
      }
      if (opts.edit && row && !isRaw(row.target)) setSession(sessionFromRow(row))
      else if (session && row?.key !== session.key) {
        // Leaving a cell with unsaved text keeps it (as translated) rather than dropping it.
        if (!opts.skipSave) saveIfDirty()
        setSession(null)
      }
    },
    [rows, session, sessionFromRow, saveIfDirty],
  )

  const startEdit = useCallback(
    (index = selIndex) => {
      if (project.read_only) return toast.info('This project is read-only.')
      const row = rows.row(index)
      if (row) setSession(sessionFromRow(row))
    },
    [rows, selIndex, sessionFromRow, project.read_only],
  )

  const commit = useCallback(
    async (value: Value | null, action: CommitAction) => {
      const s = session
      if (!s) return
      const changed = JSON.stringify(value ?? null) !== JSON.stringify(s.value ?? null)
      try {
        if (changed) {
          await api.editCell(s.key, s.loc, value, action === 'review' && value != null ? 'reviewed' : 'translated')
        } else if (action === 'review' && value != null && s.status !== 'reviewed') {
          await api.setStatus(s.key, s.loc, 'reviewed')
        }
      } catch (e) {
        toast.error(errorMessage(e))
        return
      }
      const editingRow = rows.row(selIndex)?.key === s.key && s.loc === target
      if (action === 'stay' || !editingRow) {
        setSession({ ...s, value, status: changed ? (action === 'review' ? 'reviewed' : 'translated') : s.status, nonce: Date.now() })
        if (action !== 'stay') setSession(null)
        return
      }
      const next = selIndex + (action === 'prev' ? -1 : 1)
      const row = rows.row(next)
      if (next < 0 || next >= rows.total || !row) {
        setSession(null)
        document.querySelector<HTMLElement>('[data-rows-table]')?.focus()
        return
      }
      select(next, { edit: !isRaw(row.target), skipSave: true })
    },
    [session, rows, selIndex, target, select],
  )

  const cancelEdit = useCallback(() => {
    setSession(null)
    document.querySelector<HTMLElement>('[data-rows-table]')?.focus()
  }, [])

  const editLocale = useCallback(
    (loc: string, cell: CellInfo_Serialize | undefined) => {
      if (!detail) return
      const srcCell = detail.cells.find((c) => c.loc === src)
      setSession({
        key: detail.key.key,
        name: detail.key.name,
        loc,
        value: cell?.value ?? null,
        source: srcCell?.value ?? null,
        status: cell?.status ?? null,
        isSource: loc === src,
        nonce: Date.now(),
      })
    },
    [detail, src],
  )

  const onRowSelect = useCallback(
    (i: number, row: Row_Serialize, m: { shift: boolean; mod: boolean }) => {
      if (m.mod) {
        setMulti((prev) => {
          const next = new Set(prev)
          if (next.has(row.key)) next.delete(row.key)
          else next.add(row.key)
          return next
        })
        setAnchor(i)
        return
      }
      if (m.shift && anchor >= 0) {
        const next = new Set<string>()
        for (let k = Math.min(anchor, i); k <= Math.max(anchor, i); k++) {
          const r = rows.row(k)
          if (r) next.add(r.key)
        }
        setMulti(next)
        setSelIndex(i)
        setSelKey(row.key)
        return
      }
      select(i, { scroll: false })
    },
    [anchor, rows, select],
  )

  const pageRows = () => Math.max(1, Math.floor((document.querySelector('[data-rows-table]')?.clientHeight ?? 600) / ROW_HEIGHT) - 1)

  const onTableKey = (e: KeyboardEvent<HTMLDivElement>) => {
    const moves: Record<string, () => number> = {
      ArrowDown: () => selIndex + 1,
      ArrowUp: () => Math.max(0, selIndex - 1),
      PageDown: () => selIndex + pageRows(),
      PageUp: () => selIndex - pageRows(),
      Home: () => 0,
      End: () => rows.total - 1,
    }
    if (moves[e.key]) {
      e.preventDefault()
      select(selIndex < 0 ? 0 : moves[e.key]())
    } else if (e.key === 'Enter' && selIndex >= 0) {
      e.preventDefault()
      startEdit()
    } else if (e.key === 'Escape') {
      setMulti(selKey ? new Set([selKey]) : new Set())
    }
  }

  const undo = useCallback(() => attempt(api.undo()), [])
  const redo = useCallback(() => attempt(api.redo()), [])

  // Global shortcuts: undo/redo outside text fields (CodeMirror has its own history), search.
  useEffect(() => {
    const handler = (e: globalThis.KeyboardEvent) => {
      const mod = e.metaKey || e.ctrlKey
      if (!mod || e.altKey) return
      const k = e.key.toLowerCase()
      if (k === 'f') {
        e.preventDefault()
        searchRef.current?.focus()
        searchRef.current?.select()
        return
      }
      if (document.querySelector('[role="dialog"],[role="alertdialog"]')) return
      if (isTypingTarget(e.target)) return
      if (k === 'z' || k === 'y') {
        e.preventDefault()
        if (project.read_only) return
        if ((k === 'z' && e.shiftKey) || k === 'y') {
          if (project.can_redo) redo()
        } else if (project.can_undo) undo()
      } else if (k === ',') {
        e.preventDefault()
        setSettingsTab('ai')
        setDialog('settings')
      }
    }
    window.addEventListener('keydown', handler)
    return () => window.removeEventListener('keydown', handler)
  }, [project, undo, redo])

  const toggleFilter = (f: Filter) => setFilters((fs) => (fs.includes(f) ? fs.filter((x) => x !== f) : [...fs, f]))

  const closeProject = async () => {
    await saveIfDirty()
    await attempt(api.closeProject())
    onClosed()
  }

  const nsName = ns ? (project.namespaces.find((n) => n.id === ns)?.name ?? null) : null
  const selectedKeys = useMemo(() => [...multi], [multi])
  const emptyText = search || filters.length ? 'No keys match the search or filters.' : 'No keys yet. Import strings or add a key.'

  return (
    <div className="flex h-full">
      <Sidebar
        project={project}
        stats={stats}
        ns={ns}
        target={target}
        onNs={setNs}
        onTarget={(l) => {
          setSession(null)
          setTarget(l)
        }}
        onSettings={() => {
          setSettingsTab('ai')
          setDialog('settings')
        }}
        onClose={closeProject}
      />
      <main className="flex min-w-0 flex-1 flex-col">
        <Toolbar
          searchRef={searchRef}
          search={searchInput}
          onSearch={setSearchInput}
          filters={filters}
          onToggleFilter={toggleFilter}
          onClearFilters={() => setFilters([])}
          canUndo={project.can_undo}
          canRedo={project.can_redo}
          onUndo={undo}
          onRedo={redo}
          onNewKey={() => setDialog('newkey')}
          onImport={() => {
            setImportPreset(null)
            setDialog('import')
          }}
          onExport={() => setDialog('export')}
          onTranslate={() => setDialog('translate')}
          ai={ai.state}
          shared={project.shared}
          readOnly={project.read_only}
        />
        {project.read_only && (
          <div className="flex items-center gap-2 border-b bg-st-outdated-bg px-3 py-1.5 text-[12.5px] text-st-outdated" role="status">
            <Lock className="size-3.5" />
            This project was written by a newer version of L10nKit, or its folder is not writable. It is open read-only.
          </div>
        )}
        <div className="flex min-h-0 flex-1">
          <RowsTable
            rows={rows}
            sourceLocale={src}
            target={target}
            selectedIndex={selIndex}
            selectedKeys={multi}
            scrollNonce={scrollNonce}
            sort={sort}
            onSort={setSort}
            onSelect={onRowSelect}
            onActivate={(i) => {
              select(i, { scroll: false })
              startEdit(i)
            }}
            onKeyDown={onTableKey}
            emptyText={emptyText}
          />
          <Inspector
            project={project}
            detail={detail && detail.key.key === selKey ? detail : null}
            pending={!!selKey}
            session={session}
            editorRef={editorRef}
            categories={categories}
            onEdit={editLocale}
            onCommit={commit}
            onCancel={cancelEdit}
            onDeleted={() => {
              setSelKey(null)
              setSession(null)
            }}
          />
        </div>
      </main>

      <ImportDialog
        open={dialog === 'import'}
        onOpenChange={(o) => setDialog(o ? 'import' : null)}
        project={project}
        preset={importPreset}
      />
      <ExportDialog
        open={dialog === 'export'}
        onOpenChange={(o) => setDialog(o ? 'export' : null)}
        project={project}
        onImportFirst={(platform, folder) => {
          setImportPreset({ platform, folder })
          setDialog('import')
        }}
      />
      <TranslateDialog
        open={dialog === 'translate'}
        onOpenChange={(o) => setDialog(o ? 'translate' : null)}
        project={project}
        ns={ns}
        nsName={nsName}
        target={target}
        selectedKeys={selectedKeys}
        ai={ai}
        onOpenSettings={() => {
          setSettingsTab('ai')
          setDialog('settings')
        }}
        onShowDrafts={() => setFilters(['ai_draft'])}
      />
      <NewKeyDialog
        open={dialog === 'newkey'}
        onOpenChange={(o) => setDialog(o ? 'newkey' : null)}
        project={project}
        ns={ns}
        onCreated={(key) => {
          setSelIndex(-1)
          setSelKey(key)
        }}
      />
      <SettingsDialog
        open={dialog === 'settings'}
        onOpenChange={(o) => setDialog(o ? 'settings' : null)}
        tab={settingsTab}
        project={project}
        author={author}
        version={version}
        onAuthorChanged={onAuthorChanged}
      />
    </div>
  )
}
