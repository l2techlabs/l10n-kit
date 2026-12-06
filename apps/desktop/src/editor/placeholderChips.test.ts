import { afterEach, expect, test } from 'vitest'
import { EditorState } from '@codemirror/state'
import { EditorView } from '@codemirror/view'
import { placeholderChips } from './placeholderChips'

let view: EditorView | null = null
afterEach(() => view?.destroy())

function mount(doc: string) {
  view = new EditorView({ parent: document.body, state: EditorState.create({ doc, extensions: [placeholderChips] }) })
  return view
}

function atomic(v: EditorView) {
  const out: [number, number][] = []
  for (const f of v.state.facet(EditorView.atomicRanges)) f(v).between(0, v.state.doc.length, (from, to) => void out.push([from, to]))
  return out
}

test('placeholders render as atomic chips; {{ }} stay text', () => {
  const v = mount('Hi {name}, {{literal}} and {count}')
  const chips = [...v.contentDOM.querySelectorAll('.ph-chip')].map((e) => e.textContent)
  expect(chips).toEqual(['name', 'count'])
  expect(v.contentDOM.textContent).toContain('{{literal}}')
  expect(atomic(v)).toEqual([
    [3, 9],
    [27, 34],
  ])
  // The document itself is unchanged: chips are only a view.
  expect(v.state.doc.toString()).toBe('Hi {name}, {{literal}} and {count}')
})

test('typing a placeholder turns it into a chip', () => {
  const v = mount('Hello ')
  v.dispatch({ changes: { from: 6, insert: '{user}' } })
  expect([...v.contentDOM.querySelectorAll('.ph-chip')].map((e) => e.textContent)).toEqual(['user'])
  // "{{user}": `{{` is a literal brace pair, so there is no placeholder any more (same as the Rust rule).
  v.dispatch({ changes: { from: 6, insert: '{' } })
  expect(atomic(v)).toEqual([])
  // "{{{user}": a literal brace, then the placeholder again.
  v.dispatch({ changes: { from: 6, insert: '{' } })
  expect(atomic(v)).toEqual([[8, 14]])
})
