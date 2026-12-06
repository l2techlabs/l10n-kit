import { describe, expect, test } from 'vitest'
import { PLACEHOLDER_RE, placeholderMismatch, placeholderNames, tokenize, unescapeBraces } from './placeholders'

describe('tokenize (mirrors crates/core value::tokens)', () => {
  test('plain placeholders', () => {
    expect(tokenize('Hello {name}!')).toEqual([
      { kind: 'text', text: 'Hello ' },
      { kind: 'ph', name: 'name', text: '{name}' },
      { kind: 'text', text: '!' },
    ])
    expect(placeholderNames('{a}{b_2} {_c}')).toEqual(['a', 'b_2', '_c'])
  })

  test('{{ and }} are literal braces, never placeholders', () => {
    expect(placeholderNames('{{name}}')).toEqual([])
    expect(placeholderNames('{{{name}')).toEqual(['name'])
    expect(placeholderNames('{{{name}}}')).toEqual(['name'])
    expect(placeholderNames('}}{x}')).toEqual(['x'])
    expect(tokenize('{{name}}')).toEqual([{ kind: 'text', text: '{{name}}' }])
    expect(unescapeBraces('{{name}} }}')).toBe('{name} }')
  })

  test('invalid forms stay literal', () => {
    expect(placeholderNames('{} {1a} {a b} {a-b} {é} {a')).toEqual([])
    expect(placeholderNames('{a{b}')).toEqual(['b'])
    expect(placeholderNames('{a}}')).toEqual(['a'])
  })

  test('text round-trips through the tokens', () => {
    const s = 'x {{y}} {z} {1} }} {'
    expect(tokenize(s).map((t) => t.text).join('')).toBe(s)
  })

  test('the CodeMirror regexp agrees with tokenize', () => {
    const alphabet = ['{', '}', 'a', '1', '_', ' ', 'é']
    let seed = 7
    const rand = () => (seed = (seed * 1103515245 + 12345) % 2 ** 31) / 2 ** 31
    for (let n = 0; n < 2000; n++) {
      const s = Array.from({ length: 1 + Math.floor(rand() * 12) }, () => alphabet[Math.floor(rand() * alphabet.length)]).join('')
      const viaRe = [...s.matchAll(new RegExp(PLACEHOLDER_RE.source, 'g'))].filter((m) => m[1]).map((m) => m[1])
      expect(viaRe, s).toEqual(placeholderNames(s))
    }
  })

  test('mismatch', () => {
    expect(placeholderMismatch(['a', 'b'], ['b', 'c'])).toEqual({ missing: ['a'], extra: ['c'] })
  })
})
