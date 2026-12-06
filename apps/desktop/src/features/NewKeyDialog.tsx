import { useState } from 'react'
import type { ProjectInfo_Serialize } from '@/bindings'
import { Button } from '@/components/ui/button'
import { Dialog, DialogBody, DialogContent, DialogFooter } from '@/components/ui/dialog'
import { Field, Input, NativeSelect } from '@/components/ui/input'
import { api } from '@/lib/api'
import { errorMessage } from '@/lib/utils'
import { ErrorText } from './Feedback'

type Props = {
  open: boolean
  onOpenChange: (o: boolean) => void
  project: ProjectInfo_Serialize
  ns: string | null
  onCreated: (key: string) => void
}

export function NewKeyDialog(props: Props) {
  return (
    <Dialog open={props.open} onOpenChange={props.onOpenChange}>
      <DialogContent title="New key">{props.open && <NewKeyForm {...props} />}</DialogContent>
    </Dialog>
  )
}

function NewKeyForm({ project, ns, onOpenChange, onCreated }: Props) {
  const [space, setSpace] = useState(ns ?? project.namespaces[0]?.id ?? '')
  const [name, setName] = useState('')
  const [error, setError] = useState<string | null>(null)
  const submit = async () => {
    try {
      const key = await api.addKey(space, name.trim())
      onCreated(key)
      onOpenChange(false)
    } catch (e) {
      setError(errorMessage(e))
    }
  }
  return (
    <form
      className="contents"
      onSubmit={(e) => {
        e.preventDefault()
        submit()
      }}
    >
      <DialogBody>
        <Field label="Namespace" htmlFor="nk-ns">
          <NativeSelect id="nk-ns" value={space} onChange={(e) => setSpace(e.target.value)}>
            {project.namespaces.map((n) => (
              <option key={n.id} value={n.id}>
                {n.name}
              </option>
            ))}
          </NativeSelect>
        </Field>
        <Field label="Key name" htmlFor="nk-name">
          <Input id="nk-name" autoFocus className="font-mono" value={name} onChange={(e) => setName(e.target.value)} placeholder="settings.title" />
        </Field>
        {error && <ErrorText>{error}</ErrorText>}
      </DialogBody>
      <DialogFooter>
        <Button variant="outline" onClick={() => onOpenChange(false)}>
          Cancel
        </Button>
        <Button type="submit" disabled={!space || !name.trim()}>
          Add key
        </Button>
      </DialogFooter>
    </form>
  )
}
