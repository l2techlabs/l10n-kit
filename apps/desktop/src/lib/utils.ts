import { clsx, type ClassValue } from 'clsx'
import { twMerge } from 'tailwind-merge'

export function cn(...inputs: ClassValue[]) {
  return twMerge(clsx(inputs))
}

/** Commands reject with a plain string; anything else is turned into readable text. */
export function errorMessage(e: unknown): string {
  if (typeof e === 'string') return e
  if (e instanceof Error) return e.message
  try {
    return JSON.stringify(e)
  } catch {
    return String(e)
  }
}

export function formatTime(ms: number | null | undefined): string {
  if (ms == null) return 'unknown time'
  return new Date(ms).toLocaleString(undefined, { dateStyle: 'medium', timeStyle: 'short' })
}

export function formatAgo(ms: number | null | undefined, now = Date.now()): string {
  if (ms == null || ms <= 0) return 'never'
  const s = Math.max(0, Math.round((now - ms) / 1000))
  if (s < 5) return 'just now'
  if (s < 60) return `${s}s ago`
  const m = Math.round(s / 60)
  if (m < 60) return `${m} min ago`
  return new Date(ms).toLocaleTimeString(undefined, { timeStyle: 'short' })
}

export const PLATFORMS = ['ios', 'android', 'kmp', 'flutter', 'json', 'web', 'sheet'] as const

/**
 * The platforms apps load strings from. The spreadsheet is a hand-off for translators: a key's
 * platform scope and per-platform names never apply to it.
 */
export const APP_PLATFORMS = PLATFORMS.filter((p) => p !== 'sheet')

export const PLATFORM_LABEL: Record<(typeof PLATFORMS)[number], string> = {
  ios: 'iOS',
  android: 'Android',
  kmp: 'Kotlin Multiplatform',
  flutter: 'Flutter',
  json: 'JSON',
  web: 'Web (i18next)',
  sheet: 'Spreadsheet (CSV/Excel)',
}

export const PLATFORM_FOLDER_HINT: Record<(typeof PLATFORMS)[number], string> = {
  ios: 'The folder that contains your .xcstrings files.',
  android: 'The res folder (it contains values, values-de, …).',
  kmp: 'The composeResources folder.',
  flutter: 'The folder with your .arb files.',
  json: 'The folder with <locale>.json files, or <locale>/<namespace>.json.',
  web: 'The i18next locales folder (it contains en/translation.json, de/translation.json, …).',
  sheet: 'A .csv, .xlsx, .xls or .ods file: one row per key, one column per language.',
}

/** Spreadsheets are imported from a file; every other platform from a folder. */
export const SHEET_EXTENSIONS = ['csv', 'xlsx', 'xls', 'ods']
