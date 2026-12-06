import { useEffect, useImperativeHandle, useRef, type Ref } from 'react'
import { EditorState, type Extension } from '@codemirror/state'
import { EditorView, keymap, placeholder as cmPlaceholder } from '@codemirror/view'
import { defaultKeymap, history, historyKeymap } from '@codemirror/commands'
import { placeholderChips } from './placeholderChips'

export type CommitAction = 'stay' | 'next' | 'prev' | 'review'

export type CellEditorHandle = {
  /** Replaces the document (new cell or plural form) and resets undo history. */
  load: (text: string) => void
  text: () => string
  insert: (text: string) => void
  focus: () => void
}

type Props = {
  ref?: Ref<CellEditorHandle>
  onCommit: (action: CommitAction) => void
  onCancel: () => void
  onChange?: (text: string) => void
  label: string
}

function baseExtensions(handlers: { current: Pick<Props, 'onCommit' | 'onCancel' | 'onChange'> }): Extension[] {
  const run = (f: () => void) => (view: EditorView) => {
    if (view.composing) return false // let the IME finish
    f()
    return true
  }
  return [
    history(),
    keymap.of([
      { key: 'Tab', run: run(() => handlers.current.onCommit('next')) },
      { key: 'Shift-Tab', run: run(() => handlers.current.onCommit('prev')) },
      { key: 'Mod-Enter', run: run(() => handlers.current.onCommit('review')) },
      { key: 'Mod-s', run: run(() => handlers.current.onCommit('stay')), preventDefault: true },
      { key: 'Escape', run: run(() => handlers.current.onCancel()) },
      ...historyKeymap,
      ...defaultKeymap,
    ]),
    EditorView.lineWrapping,
    EditorView.contentAttributes.of({ dir: 'auto', spellcheck: 'true', autocapitalize: 'off' }),
    EditorView.perLineTextDirection.of(true),
    cmPlaceholder('Empty'),
    placeholderChips,
    EditorView.updateListener.of((u) => {
      if (u.docChanged) handlers.current.onChange?.(u.state.doc.toString())
    }),
  ]
}

/**
 * The one CodeMirror instance of the app. It is created once and re-used for every cell: `load()`
 * swaps the document. Placeholders show as atomic chips; `{{` / `}}` stay literal text.
 */
export function CellEditor({ ref, onCommit, onCancel, onChange, label }: Props) {
  const host = useRef<HTMLDivElement>(null)
  const view = useRef<EditorView | null>(null)
  const handlers = useRef({ onCommit, onCancel, onChange })
  useEffect(() => {
    handlers.current = { onCommit, onCancel, onChange }
  })

  useEffect(() => {
    const v = new EditorView({
      parent: host.current!,
      state: EditorState.create({ doc: '', extensions: baseExtensions(handlers) }),
    })
    view.current = v
    return () => {
      v.destroy()
      view.current = null
    }
  }, [])

  useEffect(() => {
    view.current?.contentDOM.setAttribute('aria-label', label)
  }, [label])

  useImperativeHandle(
    ref,
    () => ({
      load: (text) => {
        const v = view.current
        if (!v) return
        v.setState(EditorState.create({ doc: text, selection: { anchor: text.length }, extensions: baseExtensions(handlers) }))
        v.contentDOM.setAttribute('aria-label', label)
      },
      text: () => view.current?.state.doc.toString() ?? '',
      insert: (text) => {
        const v = view.current
        if (!v) return
        const { from, to } = v.state.selection.main
        v.dispatch({ changes: { from, to, insert: text }, selection: { anchor: from + text.length }, scrollIntoView: true })
        v.focus()
      },
      focus: () => view.current?.focus(),
    }),
    [label],
  )

  return <div ref={host} />
}
