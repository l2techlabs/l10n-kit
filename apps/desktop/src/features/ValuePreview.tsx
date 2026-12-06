import { tokenize, unescapeBraces } from '@/lib/placeholders'
import { isPlural, isRaw, type Value } from '@/lib/values'
import { cn } from '@/lib/utils'

/** Text with `{name}` placeholders shown as chips and `{{`/`}}` shown as single braces. */
export function PlaceholderText({ text, className }: { text: string; className?: string }) {
  return (
    <span dir="auto" className={className}>
      {tokenize(text).map((t, i) =>
        t.kind === 'ph' ? (
          <span key={i} className="ph-chip">
            {t.name}
          </span>
        ) : (
          <span key={i}>{unescapeBraces(t.text)}</span>
        ),
      )}
    </span>
  )
}

/** Compact, clamped preview of a cell value for the table. */
export function ValuePreview({ value, empty, className }: { value: Value | null | undefined; empty?: string; className?: string }) {
  if (value == null || value === '') {
    return <span className={cn('italic text-muted-foreground', className)}>{empty ?? ''}</span>
  }
  if (typeof value === 'string') return <PlaceholderText text={value} className={cn('line-clamp-2 break-words', className)} />
  if (isRaw(value)) {
    return <span className={cn('italic text-muted-foreground', className)}>Raw value ({value.raw.format}), read-only</span>
  }
  if (isPlural(value)) {
    const forms = Object.keys(value.plural)
    const shown = value.plural.other ?? value.plural[forms[0]] ?? ''
    return (
      <span className={cn('line-clamp-2 break-words', className)}>
        <span className="mr-1 rounded border px-1 text-[10.5px] text-muted-foreground" title={`Plural: ${forms.join(', ')}`}>
          plural
        </span>
        <PlaceholderText text={shown} />
      </span>
    )
  }
  return null
}
