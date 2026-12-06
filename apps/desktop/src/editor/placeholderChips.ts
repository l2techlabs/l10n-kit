import { Decoration, EditorView, MatchDecorator, ViewPlugin, WidgetType, type DecorationSet, type ViewUpdate } from '@codemirror/view'
import { PLACEHOLDER_RE } from '@/lib/placeholders'

/** A non-editable chip for a neutral `{name}` placeholder. */
class PlaceholderWidget extends WidgetType {
  constructor(readonly name: string) {
    super()
  }
  eq(other: PlaceholderWidget) {
    return other.name === this.name
  }
  toDOM() {
    const el = document.createElement('span')
    el.className = 'ph-chip'
    el.textContent = this.name
    el.title = `Placeholder {${this.name}}`
    el.setAttribute('aria-label', `placeholder ${this.name}`)
    return el
  }
  ignoreEvent() {
    return false
  }
}

const matcher = new MatchDecorator({
  regexp: new RegExp(PLACEHOLDER_RE.source, 'g'),
  // `{{` and `}}` match too (so they are consumed as pairs) but get no decoration.
  decorate: (add, from, to, match) => {
    if (match[1]) add(from, to, Decoration.replace({ widget: new PlaceholderWidget(match[1]) }))
  },
})

/** Renders placeholders as atomic chips: the cursor skips them and Backspace deletes a whole chip. */
export const placeholderChips = ViewPlugin.fromClass(
  class {
    decorations: DecorationSet
    constructor(view: EditorView) {
      this.decorations = matcher.createDeco(view)
    }
    update(u: ViewUpdate) {
      this.decorations = matcher.updateDeco(u, this.decorations)
    }
  },
  {
    decorations: (v) => v.decorations,
    provide: (plugin) => EditorView.atomicRanges.of((view) => view.plugin(plugin)?.decorations ?? Decoration.none),
  },
)
