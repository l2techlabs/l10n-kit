/** Deterministic fake project data for the browser preview (never loaded inside Tauri). */
import type {
  CellValue_Serialize,
  ExportPrefs_Serialize,
  GlossaryBody_Serialize,
  HeadInfo_Serialize,
  HistoryEntry_Serialize,
  KeyBody_Serialize,
  NamespaceInfo,
  Placeholder_Serialize,
  Platform,
  Status,
} from '@/bindings'

export type CellRec = {
  value: CellValue_Serialize | null
  status: Status
  src: string | null
  conflict: boolean
  heads: HeadInfo_Serialize[]
}

export type KeyRec = { body: KeyBody_Serialize; cells: Record<string, CellRec>; history: HistoryEntry_Serialize[] }

/** Everything an undo step restores. */
export type ProjData = {
  source: string | null
  locales: string[]
  namespaces: Omit<NamespaceInfo, 'keys'>[]
  keys: KeyRec[]
  aiInstructions: string
  glossary: GlossaryBody_Serialize[]
}

export type Proj = {
  id: string
  name: string
  path: string
  data: ProjData
  undo: ProjData[]
  redo: ProjData[]
  exportPrefs: ExportPrefs_Serialize
  importFolders: [Platform, string][]
  /** Destinations that were overwritten, so they no longer hold unknown keys. */
  overwritten: Set<string>
}

export function rng(seed: number) {
  let a = seed >>> 0
  return () => {
    a = (a + 0x6d2b79f5) >>> 0
    let t = a
    t = Math.imul(t ^ (t >>> 15), t | 1)
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61)
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296
  }
}

/** Short stable hash of a value, used as the cell `src`. */
export function hashValue(v: CellValue_Serialize | null | undefined): string | null {
  if (v == null) return null
  const s = JSON.stringify(v)
  let h = 0x811c9dc5
  for (let i = 0; i < s.length; i++) h = Math.imul(h ^ s.charCodeAt(i), 0x01000193)
  return (h >>> 0).toString(16)
}

export function isEmpty(v: CellValue_Serialize | null | undefined): boolean {
  if (v == null) return true
  if (typeof v === 'string') return v === ''
  if ('plural' in v && v.plural) return Object.values(v.plural).every((s) => s === '')
  return false
}

export function valueText(v: CellValue_Serialize | null | undefined): string {
  if (v == null) return ''
  if (typeof v === 'string') return v
  if ('plural' in v && v.plural) return Object.values(v.plural).join(' ')
  return ''
}

export function placeholderNames(text: string): string[] {
  const out: string[] = []
  for (const m of text.matchAll(/\{\{|\}\}|\{([A-Za-z_][A-Za-z0-9_]*)\}/g)) {
    if (m[1] && !out.includes(m[1])) out.push(m[1])
  }
  return out
}

export function placeholderTable(text: string): Placeholder_Serialize[] {
  return placeholderNames(text).map((name, i, all) => {
    const int = name === 'count'
    const pos = all.length > 1 ? `${i + 1}$` : ''
    return {
      name,
      type: int ? 'int' : 'string',
      spec: { ios: int ? `%${pos}lld` : `%${pos}@`, android: int ? `%${i + 1}$d` : `%${i + 1}$s` },
    }
  })
}

let idCounter = 0
export function newId(prefix: string): string {
  idCounter += 1
  return `${prefix}${Date.now().toString(36)}${idCounter.toString(36).padStart(4, '0')}`
}

// [en, de, ar]
const TEMPLATES: [string, string, string][] = [
  ['Welcome back, {name}!', 'Willkommen zurück, {name}!', 'مرحبًا بعودتك، {name}!'],
  ['You have {count} new messages', 'Du hast {count} neue Nachrichten', 'لديك {count} رسائل جديدة'],
  ['Save changes', 'Änderungen speichern', 'حفظ التغييرات'],
  ['Are you sure you want to delete {item}?', 'Möchtest du {item} wirklich löschen?', 'هل أنت متأكد أنك تريد حذف {item}؟'],
  ['Use {{braces}} to insert a variable', 'Verwende {{Klammern}}, um eine Variable einzufügen', 'استخدم {{الأقواس}} لإدراج متغير'],
  ['Last updated {date}', 'Zuletzt aktualisiert {date}', 'آخر تحديث {date}'],
  ['Tap to continue', 'Tippe, um fortzufahren', 'اضغط للمتابعة'],
  ['Search {query} in {category}', 'Suche {query} in {category}', 'ابحث عن {query} في {category}'],
  ['Something went wrong. Please try again.', 'Etwas ist schiefgelaufen. Bitte versuche es erneut.', 'حدث خطأ ما. يرجى المحاولة مرة أخرى.'],
  ['Your order #{orderId} has shipped', 'Deine Bestellung #{orderId} wurde versandt', 'تم شحن طلبك رقم {orderId}'],
  ['Sign in with {provider}', 'Mit {provider} anmelden', 'تسجيل الدخول باستخدام {provider}'],
  ['Turn on notifications to never miss an update from {name}.', 'Aktiviere Mitteilungen, um kein Update von {name} zu verpassen.', 'شغّل الإشعارات حتى لا تفوتك أي تحديثات من {name}.'],
  ['Free shipping on orders over {amount}', 'Kostenloser Versand ab {amount}', 'شحن مجاني للطلبات التي تزيد عن {amount}'],
  ['Cancel', 'Abbrechen', 'إلغاء'],
  ['Remove {name} from this list?', '{name} aus dieser Liste entfernen?', 'إزالة {name} من هذه القائمة؟'],
  ['Password must contain at least {min} characters', 'Das Passwort muss mindestens {min} Zeichen enthalten', 'يجب أن تحتوي كلمة المرور على {min} أحرف على الأقل'],
  ['No results found', 'Keine Ergebnisse gefunden', 'لم يتم العثور على نتائج'],
  ['Hi {firstName}, your trial ends in {days} days. Upgrade now to keep all your projects, templates and team members in one place.', 'Hallo {firstName}, deine Testphase endet in {days} Tagen. Jetzt upgraden, um alle Projekte, Vorlagen und Teammitglieder an einem Ort zu behalten.', 'مرحبًا {firstName}، تنتهي فترتك التجريبية خلال {days} أيام. قم بالترقية الآن للاحتفاظ بجميع مشاريعك وقوالبك وأعضاء فريقك في مكان واحد.'],
  ['Dark mode', 'Dunkelmodus', 'الوضع الداكن'],
  ['Shared by {owner} · {size}', 'Geteilt von {owner} · {size}', 'تمت المشاركة بواسطة {owner} · {size}'],
]

const SECTIONS: Record<string, string[]> = {
  Main: ['home', 'cart', 'checkout', 'search', 'orders', 'profile', 'notifications', 'error'],
  Settings: ['settings', 'account', 'privacy', 'billing'],
  Onboarding: ['onboarding', 'auth', 'welcome'],
}
const PARTS = ['title', 'subtitle', 'button', 'label', 'hint', 'message', 'description', 'placeholder', 'empty_state', 'confirm']
const AUTHORS = ['Preview User', 'Maria Schmidt', 'Jonas Weber', 'Layla Haddad']
const DESCS = [
  'Shown at the top of the screen.',
  'Button label, keep it short.',
  'Appears in a toast after the action completes.',
  'Placeholder in an empty text field.',
  'Error shown when the request fails.',
]

function cell(value: CellValue_Serialize, status: Status, src: string | null): CellRec {
  return { value, status, src, conflict: false, heads: [] }
}

export function demoProject(): Proj {
  const r = rng(20261206)
  const pick = <T,>(xs: T[]) => xs[Math.floor(r() * xs.length)]
  const now = Date.UTC(2026, 11, 6, 10, 0, 0)
  const namespaces = [
    { id: 'ns_main', name: 'Main', files: { ios: 'Main.xcstrings', android: 'strings.xml' } },
    { id: 'ns_settings', name: 'Settings', files: { ios: 'Settings.xcstrings', android: 'settings.xml' } },
    { id: 'ns_onboarding', name: 'Onboarding', files: { ios: 'Onboarding.xcstrings', android: 'onboarding.xml' } },
  ]
  const counts: Record<string, number> = { Main: 1200, Settings: 500, Onboarding: 300 }
  const keys: KeyRec[] = []
  let serial = 0
  for (const ns of namespaces) {
    for (let i = 0; i < counts[ns.name]; i++) {
      serial += 1
      const id = `k${serial.toString(36).padStart(5, '0')}`
      const section = SECTIONS[ns.name][i % SECTIONS[ns.name].length]
      const t = TEMPLATES[(serial * 7) % TEMPLATES.length]
      let name = `${section}.${PARTS[Math.floor(i / SECTIONS[ns.name].length) % PARTS.length]}_${i}`
      let en: CellValue_Serialize = t[0]
      let de: CellValue_Serialize = t[1]
      let ar: CellValue_Serialize = t[2]
      let translate = true
      const plural = ns.name === 'Main' && i % 80 === 5
      const raw = ns.name === 'Settings' && (i === 12 || i === 213)
      if (plural) {
        name = `cart.items_count_${i}`
        en = { plural: { one: '{count} item', other: '{count} items' }, arg: 'count' }
        de = { plural: { one: '{count} Artikel', other: '{count} Artikel' }, arg: 'count' }
        ar = {
          plural: { zero: 'لا توجد عناصر', one: 'عنصر واحد', two: 'عنصران', few: '{count} عناصر', many: '{count} عنصرًا', other: '{count} عنصر' },
          arg: 'count',
        }
      } else if (raw) {
        name = `settings.device_hint_${i}`
        en = {
          raw: {
            format: 'xcstrings',
            data: { variations: { device: { iphone: { stringUnit: { state: 'translated', value: 'Tap here' } }, mac: { stringUnit: { state: 'translated', value: 'Click here' } } } } },
          },
        }
        de = { raw: { format: 'xcstrings', data: { variations: { device: { iphone: { stringUnit: { state: 'translated', value: 'Hier tippen' } } } } } } }
      }
      if (serial === 3 || serial === 4) {
        translate = false
        name = serial === 3 ? 'app.brand_name' : 'app.support_email'
        en = serial === 3 ? 'L10nKit' : 'support@example.com'
      }
      const srcHash = hashValue(en)
      const cells: Record<string, CellRec> = { en: cell(en, 'translated', null) }
      const rd = r()
      if (translate && rd < 0.7) {
        const st: Status = rd < 0.1 ? 'ai_draft' : rd < 0.32 ? 'reviewed' : 'translated'
        cells.de = cell(de, st, r() < 0.08 ? 'stale' : srcHash)
      }
      const ra = r()
      if (translate && !raw && (ra < 0.2 || (plural && ra < 0.5))) {
        cells.ar = cell(ar, ra < 0.04 ? 'ai_draft' : 'translated', srcHash)
      }
      const placeholders = typeof en === 'string' ? placeholderTable(en) : plural ? placeholderTable('{count}') : []
      const history: HistoryEntry_Serialize[] = []
      const nh = 2 + Math.floor(r() * 3)
      for (let h = 0; h < nh; h++) {
        const loc = h === 0 ? null : h === 1 ? 'en' : 'de'
        history.push({
          id: `${id}h${h}`,
          loc,
          author: pick(AUTHORS),
          time: now - (nh - h) * 86_400_000 * (1 + Math.floor(r() * 20)),
          summary: h === 0 ? 'Created key' : h === 1 ? 'Edited en' : h === 2 ? 'Edited de' : 'Marked de reviewed',
          pending: false,
        })
      }
      history.reverse()
      keys.push({
        body: {
          key: id,
          ns: ns.id,
          name,
          desc: r() < 0.3 ? pick(DESCS) : undefined,
          pos: i,
          placeholders,
          platforms: undefined,
          names: i % 97 === 0 ? { android: `${name.replace(/\./g, '_')}_legacy` } : {},
          translate,
        },
        cells,
        history,
      })
    }
  }
  // Conflicts: three German cells with two heads each.
  for (const idx of [10, 42, 777]) {
    const k = keys[idx]
    const base = k.cells.en.value
    if (typeof base !== 'string') continue
    const a = `${typeof k.cells.de?.value === 'string' ? k.cells.de.value : base} (Version A)`
    const b = `${typeof k.cells.de?.value === 'string' ? k.cells.de.value : base} (Version B)`
    k.cells.de = {
      value: a,
      status: 'translated',
      src: hashValue(base),
      conflict: true,
      heads: [
        { id: `${k.body.key}-va`, value: a, status: 'translated', author: 'Maria Schmidt', time: now - 3_600_000 },
        { id: `${k.body.key}-vb`, value: b, status: 'reviewed', author: 'Jonas Weber', time: now - 7_200_000 },
      ],
    }
  }
  // A duplicate name (concurrent rename and create).
  keys[101].body.name = keys[100].body.name
  // A few right-to-left strings with mixed content.
  keys[20].cells.ar = cell('اضغط على "Save" لحفظ {name}', 'translated', hashValue(keys[20].cells.en.value))

  return {
    id: 'p_demo',
    name: 'Demo',
    path: '/Users/demo/Projects/Demo.l10nkit',
    data: {
      source: 'en',
      locales: ['ar', 'de', 'en'],
      namespaces,
      keys,
      aiInstructions: 'Use informal "du" in German. Keep button labels short.',
      glossary: [
        { gid: 'g1', source: 'L10nKit', targets: {}, note: 'Product name', dnt: true },
        { gid: 'g2', source: 'cart', targets: { de: 'Warenkorb', ar: 'سلة التسوق' }, note: 'Shopping cart, not a vehicle' },
        { gid: 'g3', source: 'sign in', targets: { de: 'anmelden', ar: 'تسجيل الدخول' } },
      ],
    },
    undo: [],
    redo: [],
    exportPrefs: {
      selected: ['ios', 'android'],
      destinations: { ios: '/Users/demo/Code/DemoApp/DemoApp/Resources', android: '/Users/demo/Code/demo-android/app/src/main/res' },
      include_ai_draft: { ios: false, android: true },
      locales: [],
      json_nested: null,
      json_indent: null,
      sheet_format: null,
    },
    importFolders: [['ios', '/Users/demo/Code/DemoApp/DemoApp/Resources']],
    overwritten: new Set(),
  }
}

export function emptyProject(parent: string, name: string, source: string): Proj {
  return {
    id: newId('p'),
    name,
    path: `${parent.replace(/\/+$/, '')}/${name}.l10nkit`,
    data: {
      source,
      locales: [source],
      namespaces: [{ id: newId('ns'), name, files: {} }],
      keys: [],
      aiInstructions: '',
      glossary: [],
    },
    undo: [],
    redo: [],
    exportPrefs: { selected: [], destinations: {}, include_ai_draft: {}, locales: [], json_nested: null, json_indent: null, sheet_format: null },
    importFolders: [],
    overwritten: new Set(),
  }
}

/** A fake machine translation that keeps placeholders intact. */
export function fakeTranslate(v: CellValue_Serialize, locale: string, categories: string[]): CellValue_Serialize {
  const tag = locale.startsWith('ar') ? 'ترجمة: ' : `[${locale}] `
  if (typeof v === 'string') return tag + v
  if ('plural' in v && v.plural) {
    const other = v.plural.other ?? Object.values(v.plural)[0] ?? ''
    return { plural: Object.fromEntries(categories.map((c) => [c, tag + (v.plural[c] ?? other)])), arg: v.arg }
  }
  return v
}
