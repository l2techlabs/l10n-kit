/**
 * In-memory stand-in for the Rust commands, used only when the UI runs in a plain browser (`npx vite`).
 * It mimics the semantics of commands.rs and crates/core/src/query.rs closely enough to preview the UI.
 */
import type {
  AiDone_Serialize,
  AiProfile,
  AiProfileInfo,
  CellInfo_Serialize,
  CellValue_Deserialize,
  CellValue_Serialize,
  ExportRequest,
  FilePreview,
  GlossaryBody_Deserialize,
  ImportPreview_Serialize,
  KeyBody_Deserialize,
  KeyBody_Serialize,
  LocaleStats,
  Platform,
  PlatformPreview_Serialize,
  ProjectInfo_Serialize,
  RecentProject,
  Row_Serialize,
  RowsQuery_Deserialize,
  Status,
  SyncStatus_Serialize,
  TranslateArgs_Deserialize,
} from '@/bindings'
import type { Commands } from '@/lib/api'
import {
  demoProject,
  emptyProject,
  fakeTranslate,
  hashValue,
  isEmpty,
  newId,
  placeholderTable,
  valueText,
  type KeyRec,
  type Proj,
  type ProjData,
} from './data'

const PLATFORM_LABEL: Record<Platform, string> = {
  ios: 'iOS',
  android: 'Android',
  kmp: 'Kotlin Multiplatform',
  flutter: 'Flutter',
  json: 'JSON',
  web: 'Web (i18next)',
  sheet: 'Spreadsheet (CSV/Excel)',
}
const PRESET_URL = { openai: 'https://api.openai.com/v1', openrouter: 'https://openrouter.ai/api/v1', ollama: 'http://localhost:11434/v1' }

const delay = (min = 30, max = 120) => new Promise<void>((res) => setTimeout(res, min + Math.random() * (max - min)))

function validLocale(s: string): string | null {
  const t = s.trim().replace(/_/g, '-')
  if (!/^[A-Za-z]{2,3}(-[A-Za-z0-9]{2,8})*$/.test(t)) return null
  const [lang, ...rest] = t.split('-')
  return [lang.toLowerCase(), ...rest.map((p) => (p.length === 2 ? p.toUpperCase() : p.length === 4 ? p[0].toUpperCase() + p.slice(1).toLowerCase() : p))].join('-')
}

function pluralCats(loc: string): string[] {
  const lang = loc.split(/[-_]/)[0]
  if (lang === 'ar') return ['zero', 'one', 'two', 'few', 'many', 'other']
  if (['ja', 'zh', 'ko', 'vi', 'th', 'id'].includes(lang)) return ['other']
  if (['ru', 'uk', 'pl', 'cs'].includes(lang)) return ['one', 'few', 'many', 'other']
  return ['one', 'other']
}

function toValue(v: CellValue_Deserialize | null | undefined): CellValue_Serialize | null {
  if (v == null) return null
  if (typeof v === 'string') return v
  if ('plural' in v && v.plural) return { plural: { ...v.plural }, arg: v.arg ?? 'count' }
  if ('raw' in v && v.raw) return { raw: v.raw }
  return null
}

function toKeyBody(b: KeyBody_Deserialize): KeyBody_Serialize {
  return {
    key: b.key,
    ns: b.ns,
    name: b.name,
    desc: b.desc ?? undefined,
    pos: b.pos ?? null,
    placeholders: (b.placeholders ?? []).map((p) => ({ name: p.name, type: p.type ?? 'string', spec: p.spec, extra: p.extra ?? undefined })),
    platforms: b.platforms ?? undefined,
    names: b.names ?? {},
    translate: b.translate ?? true,
    extra: b.extra ?? undefined,
  }
}

export function createMockBackend() {
  const search = typeof location !== 'undefined' ? location.search : ''
  let author: string | null = search.includes('firstrun') ? null : 'Preview User'
  const demo = demoProject()
  const projects = new Map<string, Proj>([[demo.path, demo]])
  let current: Proj | null = search.includes('welcome') ? null : demo
  let recent: RecentProject[] = [
    { path: demo.path, name: 'Demo' },
    { path: '/Users/demo/Projects/Marketing Site.l10nkit', name: 'Marketing Site' },
  ]
  let byId = new Map<string, KeyRec>()
  const reindex = () => {
    byId = new Map((current?.data.keys ?? []).map((k) => [k.body.key, k]))
  }
  reindex()

  const profiles: AiProfileInfo[] = [{ profile: { id: 'ai_openai', name: 'OpenAI', preset: 'openai', base_url: PRESET_URL.openai, model: 'gpt-4.1-mini' }, has_key: true }]
  const runs = new Map<string, { cancelled: boolean }>()
  let pendingImport: { platform: Platform; folder: string } | null = null

  // ---- events
  const listeners = new Map<string, Set<(p: unknown) => void>>()
  const emit = (event: string, payload: unknown) => listeners.get(event)?.forEach((cb) => cb(payload))
  const changed = () => setTimeout(() => emit('project-changed', null), 0)
  const syncStatus = (): SyncStatus_Serialize => ({ pending: false, last_scan: Date.now(), incomplete: 0, invalid_files: [], read_only: false, error: null })
  setInterval(() => {
    if (current) emit('sync-status', syncStatus())
  }, 5000)

  // ---- helpers
  const cur = (): Proj => {
    if (!current) throw 'No project is open.'
    return current
  }
  const keyRec = (id: string): KeyRec => {
    const k = byId.get(id)
    if (!k) throw `Unknown key ${id}`
    return k
  }
  const snapshot = (d: ProjData): ProjData => structuredClone(d)

  /** Runs one undoable edit, then tells the UI to refetch. */
  async function mutate<T>(fn: (p: Proj) => T): Promise<T> {
    await delay()
    const p = cur()
    const before = snapshot(p.data)
    const out = fn(p)
    p.undo.push(before)
    if (p.undo.length > 100) p.undo.shift()
    p.redo = []
    reindex()
    changed()
    return out
  }

  const history = (k: KeyRec, loc: string | null, summary: string) =>
    k.history.unshift({ id: newId('h'), loc, author: author ?? 'Unknown', time: Date.now(), summary, pending: true })

  const sourceHash = (p: Proj, k: KeyRec) => (p.data.source ? hashValue(k.cells[p.data.source]?.value) : null)

  function outdated(p: Proj, k: KeyRec, loc: string): boolean {
    const c = k.cells[loc]
    if (!c || loc === p.data.source || isEmpty(c.value)) return false
    const sh = sourceHash(p, k)
    return sh !== null && c.src !== sh
  }

  function info(p: Proj): ProjectInfo_Serialize {
    const counts = new Map<string, number>()
    for (const k of p.data.keys) counts.set(k.body.ns, (counts.get(k.body.ns) ?? 0) + 1)
    return {
      id: p.id,
      name: p.name,
      path: p.path,
      source_locale: p.data.source,
      locales: [...p.data.locales].sort(),
      namespaces: p.data.namespaces.map((n) => ({ ...n, keys: counts.get(n.id) ?? 0 })),
      read_only: false,
      shared: p === demo,
      can_undo: p.undo.length > 0,
      can_redo: p.redo.length > 0,
      ai_instructions: p.data.aiInstructions,
    }
  }

  function writeCell(p: Proj, k: KeyRec, loc: string, value: CellValue_Serialize | null, status: Status) {
    k.cells[loc] = { value, status, src: loc === p.data.source ? null : sourceHash(p, k), conflict: false, heads: [] }
  }

  function exportFiles(p: Proj, req: ExportRequest, platform: Platform): FilePreview[] {
    const locs = req.locales.length ? req.locales : p.data.locales
    const states = ['changed', 'unchanged', 'new']
    const files: string[] = []
    if (platform === 'sheet') return [{ path: req.sheet_format === 'csv' ? 'strings.csv' : 'strings.xlsx', state: 'new' }]
    for (const ns of p.data.namespaces) {
      if (platform === 'ios') files.push(`${ns.name}.xcstrings`)
      else if (platform === 'web') for (const loc of locs) files.push(`${loc}/${p.data.namespaces.length > 1 ? ns.name : 'translation'}.json`)
      else
        for (const loc of locs) {
          const q = loc === p.data.source ? '' : `-${loc.replace('-', '-r')}`
          if (platform === 'android') files.push(`values${q}/${ns.name.toLowerCase()}.xml`)
          else if (platform === 'kmp') files.push(`values${q}/${ns.name.toLowerCase()}.xml`)
          else if (platform === 'flutter') files.push(`${ns.name.toLowerCase()}_${loc.replace('-', '_')}.arb`)
          else files.push(p.data.namespaces.length > 1 ? `${loc}/${ns.name}.json` : `${loc}.json`)
        }
    }
    return files.map((path, i) => ({ path, state: states[i % states.length] }))
  }

  function exportPlan(p: Proj, req: ExportRequest): PlatformPreview_Serialize[] {
    return req.platforms.map((pe) => {
      const warnings = []
      if (p === demo) {
        if (pe.platform !== 'ios')
          warnings.push({ namespace: 'Settings', key: 'settings.device_hint_12', locale: null, kind: 'raw', message: `Raw xcstrings value cannot be exported to ${PLATFORM_LABEL[pe.platform]}; skipped.` })
        warnings.push({ namespace: 'Main', key: p.data.keys[101].body.name, locale: null, kind: 'duplicate_name', message: 'Two keys share this name; the newer one was skipped.' })
      }
      const unknown = pe.platform === 'android' && p === demo && !p.overwritten.has(pe.destination)
      return {
        platform: pe.platform,
        destination: pe.destination,
        files: exportFiles(p, req, pe.platform),
        warnings,
        unknown_keys: unknown ? [{ namespace: 'Main', keys: ['legacy_banner', 'old_promo_title'] }] : [],
      }
    })
  }

  // ---- AI run
  function startRun(p: Proj, args: TranslateArgs_Deserialize): string {
    const run = newId('run')
    const state = { cancelled: false }
    runs.set(run, state)
    const src = p.data.source ?? ''
    const keySet = args.keys ? new Set(args.keys) : null
    const work = p.data.keys
      .filter((k) => k.body.translate !== false && (keySet ? keySet.has(k.body.key) : !args.ns || k.body.ns === args.ns))
      .filter((k) => isEmpty(k.cells[args.locale]?.value) && !isEmpty(k.cells[src]?.value) && !(k.cells[src]?.value as { raw?: unknown }).raw)
      .slice(0, 60)
    const total = work.length
    const failIdx = new Set([3, 7].filter((i) => i < total))
    const failed: AiDone_Serialize['failed'] = []
    let done = 0
    let written = 0
    let undoPushed = false
    const finish = (cancelled: boolean) => {
      clearInterval(timer)
      runs.delete(run)
      reindex()
      if (written) changed()
      emit('ai-done', { run, written, failed, cancelled, error: null } satisfies AiDone_Serialize)
    }
    const timer = setInterval(() => {
      if (state.cancelled) return finish(true)
      for (let n = 0; n < 5 && done + failed.length < total; n++) {
        const i = done + failed.length
        const k = work[i]
        if (failIdx.has(i)) {
          failed.push({ key: k.body.key, name: k.body.name, reason: i === 3 ? 'Placeholder mismatch: {name} is missing.' : 'Missing plural category "few".' })
          continue
        }
        if (!undoPushed) {
          p.undo.push(snapshot(p.data))
          p.redo = []
          undoPushed = true
        }
        const v = fakeTranslate(k.cells[src].value as CellValue_Serialize, args.locale, pluralCats(args.locale))
        writeCell(p, k, args.locale, v, 'ai_draft')
        history(k, args.locale, `AI draft for ${args.locale}`)
        done += 1
        written += 1
      }
      emit('ai-progress', { run, done, failed: failed.length, total })
      if (done + failed.length >= total) finish(false)
    }, 150)
    return run
  }

  const commands: Commands = {
    appInfo: async () => {
      await delay()
      return { version: '0.1.0', author, recent }
    },
    setAuthor: async (name) => {
      await delay()
      const n = name.trim()
      if (!n || n.length > 100) throw 'Enter a name between 1 and 100 characters.'
      author = n
      return null
    },
    createProject: async (parent, name, sourceLocale) => {
      await delay()
      if (!author) throw 'Set your display name first.'
      const src = validLocale(sourceLocale)
      if (!src) throw 'Enter a valid source locale, for example en or pt-BR.'
      if (!name.trim()) throw 'Enter a project name.'
      const p = emptyProject(parent, name.trim(), src)
      if (projects.has(p.path)) throw `A project already exists at ${p.path}`
      projects.set(p.path, p)
      current = p
      reindex()
      recent = [{ path: p.path, name: p.name }, ...recent.filter((r) => r.path !== p.path)]
      return info(p)
    },
    openProject: async (path) => {
      await delay(200, 400)
      if (!author) throw 'Set your display name first.'
      const clean = path.replace(/\/project\.json$/, '').replace(/\/+$/, '')
      const p = projects.get(clean)
      if (!p) throw `Not an L10nKit project folder: ${clean}`
      current = p
      reindex()
      recent = [{ path: p.path, name: p.name }, ...recent.filter((r) => r.path !== p.path)]
      return info(p)
    },
    closeProject: async () => {
      await delay()
      current = null
      reindex()
      return null
    },
    projectInfo: async () => {
      await delay()
      return current ? info(current) : null
    },
    queryRows: async (q: RowsQuery_Deserialize) => {
      await delay(20, 80)
      const p = cur()
      const src = p.data.source ?? ''
      const target = q.target
      const filters = q.filters ?? []
      const needle = q.search?.trim().toLowerCase() ?? ''
      const names = new Map<string, number>()
      for (const k of p.data.keys) names.set(`${k.body.ns}\u0000${k.body.name}`, (names.get(`${k.body.ns}\u0000${k.body.name}`) ?? 0) + 1)
      let matched = p.data.keys.filter((k) => {
        if (q.ns && k.body.ns !== q.ns) return false
        const t = k.cells[target]
        const missing = k.body.translate !== false && isEmpty(t?.value)
        if (filters.length) {
          const hit = filters.some((f) =>
            f === 'missing'
              ? missing
              : f === 'ai_draft'
                ? !!t && !isEmpty(t.value) && t.status === 'ai_draft'
                : f === 'outdated'
                  ? outdated(p, k, target)
                  : f === 'conflict'
                    ? !!t?.conflict
                    : !!t && !isEmpty(t.value) && t.status === 'reviewed',
          )
          if (!hit) return false
        }
        if (needle) {
          const hay = `${k.body.name}\n${k.body.desc ?? ''}\n${valueText(k.cells[src]?.value)}\n${valueText(t?.value)}`.toLowerCase()
          if (!hay.includes(needle)) return false
        }
        return true
      })
      const nsOrder = new Map(p.data.namespaces.map((n) => [n.id, n.id]))
      if (q.sort === 'name' || q.sort === 'name_desc') {
        matched = [...matched].sort((a, b) => a.body.name.localeCompare(b.body.name) || a.body.key.localeCompare(b.body.key))
        if (q.sort === 'name_desc') matched.reverse()
      } else {
        matched = [...matched].sort(
          (a, b) => (nsOrder.get(a.body.ns) ?? '').localeCompare(nsOrder.get(b.body.ns) ?? '') || (a.body.pos ?? 0) - (b.body.pos ?? 0) || a.body.key.localeCompare(b.body.key),
        )
      }
      const offset = Math.max(0, q.offset ?? 0)
      const limit = Math.min(5000, Math.max(0, q.limit ?? 200))
      const rows: Row_Serialize[] = matched.slice(offset, offset + limit).map((k) => {
        const t = k.cells[target]
        return {
          key: k.body.key,
          ns: k.body.ns,
          name: k.body.name,
          source: k.cells[src]?.value ?? null,
          target: t?.value ?? null,
          status: t ? t.status : null,
          missing: k.body.translate !== false && isEmpty(t?.value),
          outdated: target !== src && outdated(p, k, target),
          conflict: !!t?.conflict,
          translate: k.body.translate !== false,
          duplicate_name: (names.get(`${k.body.ns}\u0000${k.body.name}`) ?? 0) > 1,
        }
      })
      return { rows, total: matched.length }
    },
    localeStats: async () => {
      await delay(500, 700)
      const p = cur()
      const keys = p.data.keys.filter((k) => k.body.translate !== false)
      return [...p.data.locales].sort().map((code): LocaleStats => {
        const s: LocaleStats = { code, total: keys.length, filled: 0, reviewed: 0, ai_draft: 0, outdated: 0, conflict: 0 }
        for (const k of keys) {
          const c = k.cells[code]
          if (!c || isEmpty(c.value)) continue
          s.filled = (s.filled ?? 0) + 1
          if (c.status === 'reviewed') s.reviewed = (s.reviewed ?? 0) + 1
          if (c.status === 'ai_draft') s.ai_draft = (s.ai_draft ?? 0) + 1
          if (code !== p.data.source && c.src !== sourceHash(p, k)) s.outdated = (s.outdated ?? 0) + 1
          if (c.conflict) s.conflict = (s.conflict ?? 0) + 1
        }
        return s
      })
    },
    keyDetail: async (key) => {
      await delay()
      const p = cur()
      const k = byId.get(key)
      if (!k) return null
      const cells: CellInfo_Serialize[] = Object.keys(k.cells)
        .sort()
        .map((loc) => {
          const c = k.cells[loc]
          return { loc, value: c.value, status: c.status, src: c.src, outdated: outdated(p, k, loc), conflict: c.conflict, heads: c.conflict ? c.heads : [] }
        })
      return { key: structuredClone(k.body), cells, history: [...k.history] }
    },
    pluralCategories: async (locales) => {
      await delay(10, 30)
      return locales.map((locale) => ({ locale, categories: pluralCats(locale) }))
    },
    editCell: (key, loc, value, status) =>
      mutate((p) => {
        const k = keyRec(key)
        writeCell(p, k, loc, toValue(value), status)
        history(k, loc, value == null ? `Cleared ${loc}` : `Edited ${loc} (${status})`)
        return null
      }),
    setStatus: (key, loc, status) =>
      mutate(() => {
        const k = keyRec(key)
        const c = k.cells[loc]
        if (!c) throw 'This cell has no value yet.'
        k.cells[loc] = { ...c, status, conflict: false, heads: [] }
        history(k, loc, `Marked ${loc} ${status}`)
        return null
      }),
    resolveConflict: (key, loc, version) =>
      mutate((p) => {
        const k = keyRec(key)
        const head = k.cells[loc]?.heads.find((h) => h.id === version)
        if (!head) throw 'That version no longer exists.'
        writeCell(p, k, loc, head.value, head.status)
        history(k, loc, `Resolved conflict in ${loc} (kept ${head.author}'s version)`)
        return null
      }),
    addKey: (ns, name) =>
      mutate((p) => {
        if (!name.trim()) throw 'Enter a key name.'
        if (!p.data.namespaces.some((n) => n.id === ns)) throw 'Unknown namespace.'
        const pos = p.data.keys.filter((k) => k.body.ns === ns).reduce((m, k) => Math.max(m, (k.body.pos ?? 0) + 1), 0)
        const id = newId('k')
        p.data.keys.push({ body: { key: id, ns, name: name.trim(), pos, placeholders: [], names: {}, translate: true }, cells: {}, history: [] })
        history(p.data.keys[p.data.keys.length - 1], null, 'Created key')
        return id
      }),
    renameKey: (key, name) =>
      mutate(() => {
        if (!name.trim()) throw 'Enter a key name.'
        const k = keyRec(key)
        history(k, null, `Renamed from ${k.body.name}`)
        k.body.name = name.trim()
        return null
      }),
    deleteKey: (key) =>
      mutate((p) => {
        keyRec(key)
        p.data.keys = p.data.keys.filter((k) => k.body.key !== key)
        return null
      }),
    updateKey: (body) =>
      mutate(() => {
        const k = keyRec(body.key)
        k.body = toKeyBody(body)
        history(k, null, 'Updated key details')
        return null
      }),
    setLocale: (loc, present) =>
      mutate((p) => {
        const l = validLocale(loc)
        if (!l) throw 'Enter a valid locale code.'
        if (!present && l === p.data.source) throw 'The source locale cannot be removed.'
        p.data.locales = present ? [...new Set([...p.data.locales, l])] : p.data.locales.filter((x) => x !== l)
        return null
      }),
    addNamespace: (name) =>
      mutate((p) => {
        if (!name.trim()) throw 'Enter a name.'
        const id = newId('ns')
        p.data.namespaces.push({ id, name: name.trim(), files: {} })
        return id
      }),
    setProjectSetting: (name, value) =>
      mutate((p) => {
        if (name === 'source_locale') {
          const l = validLocale(value)
          if (!l) throw 'Enter a valid locale code.'
          p.data.source = l
          if (!p.data.locales.includes(l)) p.data.locales.push(l)
        } else if (name === 'ai_instructions') p.data.aiInstructions = value
        else throw `Unknown setting ${name}`
        return null
      }),
    undo: async () => {
      await delay()
      const p = cur()
      const prev = p.undo.pop()
      if (prev) {
        p.redo.push(snapshot(p.data))
        p.data = prev
        reindex()
        changed()
      }
      return null
    },
    redo: async () => {
      await delay()
      const p = cur()
      const next = p.redo.pop()
      if (next) {
        p.undo.push(snapshot(p.data))
        p.data = next
        reindex()
        changed()
      }
      return null
    },
    glossaryList: async () => {
      await delay()
      return structuredClone(cur().data.glossary)
    },
    glossarySave: (entry: GlossaryBody_Deserialize) =>
      mutate((p) => {
        if (!entry.source.trim()) throw 'Enter the source term.'
        const gid = entry.gid || newId('g')
        const body = { gid, source: entry.source, targets: entry.targets ?? {}, note: entry.note ?? undefined, dnt: entry.dnt ?? false }
        const i = p.data.glossary.findIndex((g) => g.gid === gid)
        if (i >= 0) p.data.glossary[i] = body
        else p.data.glossary.push(body)
        return gid
      }),
    glossaryDelete: (entry) =>
      mutate((p) => {
        p.data.glossary = p.data.glossary.filter((g) => g.gid !== entry.gid)
        return null
      }),
    importPreview: async (platform, folder, sourceLocale): Promise<ImportPreview_Serialize> => {
      await delay(300, 600)
      const p = cur()
      const src = p.data.source ?? (sourceLocale ? validLocale(sourceLocale) : null)
      if (!src) throw 'Enter the source locale of these files.'
      if (!folder.trim()) throw 'Choose a folder to import.'
      pendingImport = { platform, folder }
      const fresh = p.data.keys.length === 0
      p.importFolders = [[platform, folder], ...p.importFolders.filter(([pl]) => pl !== platform)]
      return {
        platform,
        files: 4,
        source_locale: src,
        new_locales: p.data.locales.includes('fr') ? [] : ['fr'],
        namespaces: [
          { file: platform === 'ios' ? 'Main.xcstrings' : 'strings.xml', namespace: 'Main', new_namespace: fresh, keys: 1212, new_keys: fresh ? 1212 : 12, new_values: fresh ? 2400 : 37, changed_values: fresh ? 0 : 5, unchanged_values: fresh ? 0 : 2310 },
          { file: platform === 'ios' ? 'Checkout.xcstrings' : 'checkout.xml', namespace: 'Checkout', new_namespace: true, keys: 6, new_keys: 6, new_values: 18, changed_values: 0, unchanged_values: 0 },
        ],
        warnings: [
          { namespace: 'Main', key: 'home.greeting_legacy', locale: 'fr', kind: 'placeholder_mismatch', message: 'The fr translation uses {user} but the source uses {name}.' },
          { namespace: 'Checkout', key: 'checkout.device_hint', locale: null, kind: 'raw', message: 'Device variations are kept as a raw value and can only be exported to iOS.' },
        ],
      }
    },
    importApply: () =>
      mutate((p) => {
        if (!pendingImport) throw 'Preview the import first.'
        pendingImport = null
        if (!p.data.locales.includes('fr')) p.data.locales.push('fr')
        let ns = p.data.namespaces.find((n) => n.name === 'Checkout')
        if (!ns) {
          ns = { id: newId('ns'), name: 'Checkout', files: {} }
          p.data.namespaces.push(ns)
        }
        const src = p.data.source ?? 'en'
        const texts = ['Pay {amount}', 'Apply coupon', 'Delivery to {city}', 'Order summary', 'Place order', 'Edit address']
        texts.forEach((t, i) => {
          const k: KeyRec = {
            body: { key: newId('k'), ns: ns.id, name: `checkout.imported_${i}`, pos: i, placeholders: placeholderTable(t), names: {}, translate: true },
            cells: {},
            history: [],
          }
          k.cells[src] = { value: t, status: 'translated', src: null, conflict: false, heads: [] }
          k.cells.fr = { value: `${t} (fr)`, status: 'translated', src: hashValue(t), conflict: false, heads: [] }
          history(k, null, 'Imported')
          p.data.keys.push(k)
        })
        return texts.length * 3
      }),
    importFolders: async () => {
      await delay()
      return [...cur().importFolders]
    },
    downloadTemplate: async (platform, parent) => {
      await delay()
      if (!parent.trim()) throw 'Choose an existing folder.'
      const files: Record<Platform, string[]> = {
        ios: ['Localizable.xcstrings'],
        android: ['values/strings.xml', 'values-fr/strings.xml'],
        kmp: ['values/strings.xml', 'values-fr/strings.xml'],
        flutter: ['app_en.arb', 'app_fr.arb'],
        json: ['en.json', 'fr.json'],
        web: ['en/translation.json', 'fr/translation.json'],
        sheet: ['strings.xlsx', 'strings.csv'],
      }
      return { folder: `${parent.replace(/\/$/, '')}/L10nKit ${PLATFORM_LABEL[platform]} template`, files: [...files[platform], 'README.txt'] }
    },
    exportPrefs: async () => {
      await delay()
      return structuredClone(cur().exportPrefs)
    },
    exportPreview: async (request) => {
      await delay(200, 500)
      const p = cur()
      if (!request.platforms.length) throw 'Select at least one platform to export.'
      p.exportPrefs = {
        selected: request.platforms.map((x) => x.platform),
        destinations: { ...p.exportPrefs.destinations, ...Object.fromEntries(request.platforms.map((x) => [x.platform, x.destination])) },
        include_ai_draft: { ...p.exportPrefs.include_ai_draft, ...Object.fromEntries(request.platforms.map((x) => [x.platform, x.include_ai_draft])) },
        locales: request.locales,
        json_nested: request.json_nested,
        json_indent: request.json_indent,
        sheet_format: request.sheet_format,
      }
      return { platforms: exportPlan(p, request) }
    },
    exportApply: async (request, overwriteUnknown) => {
      await delay(300, 700)
      const p = cur()
      const plan = exportPlan(p, request)
      const blocked = plan.find((x) => x.unknown_keys.length)
      if (blocked && !overwriteUnknown)
        throw `${PLATFORM_LABEL[blocked.platform]} files contain keys this project does not know. Import them first, or choose overwrite.`
      let written = 0
      let unchanged = 0
      for (const x of plan) {
        if (x.unknown_keys.length) p.overwritten.add(x.destination)
        for (const f of x.files) {
          if (f.state === 'unchanged') unchanged++
          else written++
        }
      }
      return { written, unchanged }
    },
    aiProfiles: async () => {
      await delay()
      return structuredClone(profiles)
    },
    saveAiProfile: async (profile: AiProfile) => {
      await delay()
      if (!profile.model.trim()) throw 'Enter a model name.'
      if (profile.preset === 'custom' && !/^https?:\/\//.test(profile.base_url)) throw 'The base URL must start with https:// or http://.'
      const saved: AiProfile = {
        ...profile,
        id: profile.id || newId('ai'),
        base_url: profile.preset === 'custom' ? profile.base_url : PRESET_URL[profile.preset],
      }
      const i = profiles.findIndex((x) => x.profile.id === saved.id)
      if (i >= 0) profiles[i] = { ...profiles[i], profile: saved }
      else profiles.push({ profile: saved, has_key: false })
      return saved.id
    },
    deleteAiProfile: async (id) => {
      await delay()
      const i = profiles.findIndex((x) => x.profile.id === id)
      if (i >= 0) profiles.splice(i, 1)
      return null
    },
    setAiKey: async (id, key) => {
      await delay()
      if (!key.trim()) throw 'Paste the API key.'
      const x = profiles.find((x) => x.profile.id === id)
      if (x) x.has_key = true
      return null
    },
    deleteAiKey: async (id) => {
      await delay()
      const x = profiles.find((x) => x.profile.id === id)
      if (x) x.has_key = false
      return null
    },
    syncNow: async () => {
      await delay(100, 300)
      const s = syncStatus()
      emit('sync-status', s)
      return s
    },
    revealProject: async () => {
      await delay()
      return cur().path
    },
    aiTranslate: async (args) => {
      await delay()
      const p = cur()
      const prof = profiles.find((x) => x.profile.id === args.profile)
      if (!prof) throw 'Choose an AI provider profile.'
      if (!prof.has_key && prof.profile.preset !== 'ollama' && prof.profile.preset !== 'custom') throw 'Add an API key for this provider first.'
      return startRun(p, args)
    },
    aiCancel: async (run) => {
      await delay(10, 30)
      const r = runs.get(run)
      if (r) r.cancelled = true
    },
  }

  return {
    commands,
    listen: (event: string, cb: (payload: unknown) => void) => {
      if (!listeners.has(event)) listeners.set(event, new Set())
      listeners.get(event)!.add(cb)
      return () => {
        listeners.get(event)?.delete(cb)
      }
    },
    pickFolder: async (title: string, defaultPath?: string): Promise<string | null> => {
      const res = window.prompt(title, defaultPath ?? '/Users/demo/Projects')
      return res && res.trim() ? res.trim() : null
    },
    pickFile: async (title: string, _extensions: string[], defaultPath?: string): Promise<string | null> => {
      const res = window.prompt(title, defaultPath ?? '/Users/demo/Downloads/strings.xlsx')
      return res && res.trim() ? res.trim() : null
    },
  }
}
