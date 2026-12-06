import * as React from 'react'
import { cn } from '@/lib/utils'

export type Tone = 'neutral' | 'missing' | 'draft' | 'outdated' | 'conflict' | 'reviewed' | 'dup' | 'primary'

const tones: Record<Tone, string> = {
  neutral: 'bg-muted text-muted-foreground',
  missing: 'bg-st-missing-bg text-st-missing',
  draft: 'bg-st-draft-bg text-st-draft',
  outdated: 'bg-st-outdated-bg text-st-outdated',
  conflict: 'bg-st-conflict-bg text-st-conflict',
  reviewed: 'bg-st-reviewed-bg text-st-reviewed',
  dup: 'bg-st-dup-bg text-st-dup',
  primary: 'bg-chip text-chip-foreground',
}

export function Badge({ tone = 'neutral', className, ...props }: React.ComponentProps<'span'> & { tone?: Tone }) {
  return (
    <span
      className={cn('inline-flex h-4 shrink-0 items-center rounded px-1 text-[10.5px] font-medium leading-none', tones[tone], className)}
      {...props}
    />
  )
}
