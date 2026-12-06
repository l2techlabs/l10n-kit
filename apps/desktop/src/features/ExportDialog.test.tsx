import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { afterEach, expect, test, vi } from 'vitest'
import type { ProjectInfo_Serialize } from '@/bindings'
import { setBackend, type Commands } from '@/lib/api'
import { ExportDialog } from './ExportDialog'

afterEach(cleanup)

const project: ProjectInfo_Serialize = {
  id: 'p1',
  name: 'New',
  path: '/tmp/New.l10nkit',
  source_locale: 'en',
  locales: ['de', 'en'],
  namespaces: [{ id: 'ns1', name: 'New', files: {}, keys: 0 }],
  read_only: false,
  shared: false,
  can_undo: false,
  can_redo: false,
  ai_instructions: '',
}

function backend(prefs: Awaited<ReturnType<Commands['exportPrefs']>>, extra: Partial<Commands> = {}) {
  setBackend({
    commands: { exportPrefs: async () => prefs, ...extra } as unknown as Commands,
    listen: () => () => {},
  })
}

const labels = ['iOS', 'Android', 'Kotlin Multiplatform', 'Flutter', 'JSON', 'Web (i18next)', 'Spreadsheet (CSV/Excel)']
const none = { json_nested: null, json_indent: null, sheet_format: null }

test('nothing is ticked for a new project', async () => {
  backend({ selected: [], destinations: {}, include_ai_draft: {}, locales: [], ...none })
  render(<ExportDialog open onOpenChange={() => {}} project={project} onImportFirst={() => {}} />)
  await waitFor(() => expect(screen.getByRole('checkbox', { name: 'iOS' }).closest('fieldset')?.disabled).toBe(false))
  for (const l of labels) expect(screen.getByRole('checkbox', { name: l }).getAttribute('aria-checked')).toBe('false')
  expect(screen.getByRole('button', { name: 'Preview' }).hasAttribute('disabled')).toBe(true)
  expect(screen.queryByLabelText('Destination')).toBeNull()
})

test('the last selection is restored', async () => {
  backend({ selected: ['android', 'json'], destinations: { android: '/a/res' }, include_ai_draft: { android: true }, locales: [], ...none })
  render(<ExportDialog open onOpenChange={() => {}} project={project} onImportFirst={() => {}} />)
  await waitFor(() => expect(screen.getByRole('checkbox', { name: 'Android' }).getAttribute('aria-checked')).toBe('true'))
  expect(screen.getByRole('checkbox', { name: 'JSON' }).getAttribute('aria-checked')).toBe('true')
  expect(screen.getByRole('checkbox', { name: 'iOS' }).getAttribute('aria-checked')).toBe('false')
  expect((screen.getAllByLabelText('Destination')[0] as HTMLInputElement).value).toBe('/a/res')
})

test('the spreadsheet file type is restored, sent with the request, and Web shares the JSON options', async () => {
  const exportPreview = vi.fn(async () => ({ platforms: [] }))
  backend(
    { selected: ['sheet', 'web'], destinations: { sheet: '/out', web: '/app/public/locales' }, include_ai_draft: {}, locales: [], json_nested: false, json_indent: 4, sheet_format: 'csv' },
    { exportPreview } as Partial<Commands>,
  )
  render(<ExportDialog open onOpenChange={() => {}} project={project} onImportFirst={() => {}} />)
  await waitFor(() => expect((screen.getByLabelText('File type') as HTMLSelectElement).value).toBe('csv'))
  expect(screen.getByText('Web (i18next) options')).toBeTruthy()
  expect((screen.getByLabelText('Shape') as HTMLSelectElement).value).toBe('flat')
  fireEvent.change(screen.getByLabelText('File type'), { target: { value: 'xlsx' } })
  fireEvent.click(screen.getByRole('button', { name: 'Preview' }))
  await waitFor(() => expect(exportPreview).toHaveBeenCalled())
  expect(exportPreview).toHaveBeenCalledWith(expect.objectContaining({ sheet_format: 'xlsx', json_nested: false, json_indent: 4 }))
})
