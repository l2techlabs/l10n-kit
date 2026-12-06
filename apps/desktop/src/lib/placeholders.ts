/**
 * Neutral placeholders, mirroring `tokens()` in crates/core/src/value.rs exactly:
 * `{name}` (ASCII letters, digits and `_`, not starting with a digit) is a placeholder;
 * `{{` and `}}` are literal braces and are skipped as a pair; anything else is literal text.
 */
export type Token = { kind: 'text'; text: string } | { kind: 'ph'; name: string; text: string }

const isIdent = (c: number) =>
  (c >= 48 && c <= 57) || (c >= 65 && c <= 90) || (c >= 97 && c <= 122) || c === 95 /* _ */
const isDigit = (c: number) => c >= 48 && c <= 57
const OPEN = 123 // {
const CLOSE = 125 // }

export function tokenize(text: string): Token[] {
  const out: Token[] = []
  let litStart = 0
  let i = 0
  while (i < text.length) {
    const c = text.charCodeAt(i)
    if ((c === OPEN || c === CLOSE) && text.charCodeAt(i + 1) === c) {
      i += 2
    } else if (c === OPEN) {
      const start = i + 1
      let j = start
      while (j < text.length && isIdent(text.charCodeAt(j))) j++
      if (j > start && j < text.length && text.charCodeAt(j) === CLOSE && !isDigit(text.charCodeAt(start))) {
        if (litStart < i) out.push({ kind: 'text', text: text.slice(litStart, i) })
        out.push({ kind: 'ph', name: text.slice(start, j), text: text.slice(i, j + 1) })
        i = j + 1
        litStart = i
      } else {
        i += 1
      }
    } else {
      i += 1
    }
  }
  if (litStart < text.length) out.push({ kind: 'text', text: text.slice(litStart) })
  return out
}

/**
 * The same rule as a global regexp for CodeMirror's MatchDecorator: a match with group 1 set is a
 * placeholder; `{{` / `}}` matches are consumed but not decorated, so they can never start a placeholder.
 */
export const PLACEHOLDER_RE = /\{\{|\}\}|\{([A-Za-z_][A-Za-z0-9_]*)\}/g

export function placeholderNames(text: string): string[] {
  return tokenize(text).flatMap((t) => (t.kind === 'ph' ? [t.name] : []))
}

/** Turns `{{` into `{` and `}}` into `}` (for display of literal text). */
export function unescapeBraces(s: string): string {
  return s.replace(/\{\{/g, '{').replace(/\}\}/g, '}')
}

/** Compares two placeholder sets; returns what the translation lacks and what it adds. */
export function placeholderMismatch(source: string[], target: string[]) {
  const s = new Set(source)
  const t = new Set(target)
  return { missing: [...s].filter((n) => !t.has(n)), extra: [...t].filter((n) => !s.has(n)) }
}
