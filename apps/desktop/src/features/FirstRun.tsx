import { useState } from 'react'
import { Button } from '@/components/ui/button'
import { Field, Input } from '@/components/ui/input'
import { api } from '@/lib/api'
import { errorMessage } from '@/lib/utils'
import { ErrorText } from './Feedback'

/** First run: the author name is written into every change, so it is asked before anything else. */
export function FirstRun({ onDone }: { onDone: (name: string) => void }) {
  const [name, setName] = useState('')
  const [error, setError] = useState<string | null>(null)
  return (
    <div className="grid h-full place-items-center bg-sidebar p-6">
      <form
        className="flex w-full max-w-sm flex-col gap-4 rounded-lg border bg-background p-6 shadow-sm"
        onSubmit={async (e) => {
          e.preventDefault()
          try {
            await api.setAuthor(name.trim())
            onDone(name.trim())
          } catch (err) {
            setError(errorMessage(err))
          }
        }}
      >
        <div>
          <h1 className="text-base font-semibold">Welcome to L10nKit</h1>
          <p className="mt-1 text-muted-foreground">
            What name should appear on your edits? Teammates see it in the history and when two edits conflict.
          </p>
        </div>
        <Field label="Your display name" htmlFor="author">
          <Input id="author" autoFocus value={name} onChange={(e) => setName(e.target.value)} maxLength={100} placeholder="Ada Lovelace" />
        </Field>
        {error && <ErrorText>{error}</ErrorText>}
        <Button type="submit" disabled={!name.trim()}>
          Continue
        </Button>
      </form>
    </div>
  )
}
