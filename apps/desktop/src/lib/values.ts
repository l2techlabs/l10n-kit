import type { CellValue_Serialize, CellValue_Deserialize } from '@/bindings'
import { placeholderNames } from './placeholders'

export type Value = CellValue_Serialize | CellValue_Deserialize
export type PluralValue = { plural: { [k: string]: string }; arg?: string }
export type RawVal = { raw: { format: string; data: unknown } }

export const isPlural = (v: Value | null | undefined): v is PluralValue & { raw?: never } =>
  !!v && typeof v === 'object' && 'plural' in v && !!v.plural
export const isRaw = (v: Value | null | undefined): v is RawVal & { plural?: never } =>
  !!v && typeof v === 'object' && 'raw' in v && !!v.raw

export const CLDR_ORDER = ['zero', 'one', 'two', 'few', 'many', 'other']

/** Plural keys in display order: exact selectors first (`=0`), then CLDR categories. */
export function sortForms(forms: string[]): string[] {
  const rank = (f: string) => (f.startsWith('=') ? -100 + Number(f.slice(1)) : CLDR_ORDER.indexOf(f))
  return [...new Set(forms)].sort((a, b) => rank(a) - rank(b))
}

/** One line of text to preview a value in the table. */
export function previewText(v: Value | null | undefined): string {
  if (v == null) return ''
  if (typeof v === 'string') return v
  if (isPlural(v)) return v.plural.other ?? Object.values(v.plural)[0] ?? ''
  if (isRaw(v)) return ''
  return ''
}

export function isEmptyValue(v: Value | null | undefined): boolean {
  if (v == null) return true
  if (typeof v === 'string') return v.length === 0
  if (isPlural(v)) return Object.values(v.plural).every((s) => !s)
  return false
}

/** Every placeholder name used anywhere in the value (plural forms merged). */
export function valuePlaceholders(v: Value | null | undefined): string[] {
  if (v == null) return []
  if (typeof v === 'string') return [...new Set(placeholderNames(v))]
  if (isPlural(v)) return [...new Set(Object.values(v.plural).flatMap(placeholderNames))]
  return []
}
