import { cleanup, render, waitFor } from '@testing-library/react'
import { useEffect } from 'react'
import { afterEach, expect, test } from 'vitest'
import type { Row_Serialize } from '@/bindings'
import { setBackend, type Commands } from '@/lib/api'
import { useRows, type RowsParams } from './useRows'

afterEach(cleanup)

/** Calls `ensure` from its own effect, like the table does (a child effect runs before the hook's). */
function Table({ rows }: { rows: ReturnType<typeof useRows> }) {
  const { ensure } = rows
  useEffect(() => {
    ensure(0, 10)
  }, [ensure])
  const first = rows.row(0) as (Row_Serialize & { target: { value: string } }) | undefined
  return <p data-testid="first">{first?.target.value ?? ''}</p>
}

function Rows({ target }: { target: string }) {
  const params: RowsParams = { ns: null, target, filters: [], search: '', sort: 'position' }
  return <Table rows={useRows(params)} />
}

test('switching the target locale fetches rows for the new locale', async () => {
  const asked: string[] = []
  setBackend({
    commands: {
      queryRows: async (q: { target: string }) => {
        asked.push(q.target)
        return { rows: [{ target: { value: `value in ${q.target}` } }], total: 1 }
      },
    } as unknown as Commands,
    listen: () => () => {},
  })
  const { rerender, getByTestId } = render(<Rows target="ar" />)
  await waitFor(() => expect(getByTestId('first').textContent).toBe('value in ar'))
  asked.length = 0
  rerender(<Rows target="de" />)
  await waitFor(() => expect(getByTestId('first').textContent).toBe('value in de'))
  expect(asked.length).toBeGreaterThan(0)
  expect(asked.every((t) => t === 'de')).toBe(true)
})
