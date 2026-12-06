import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { afterEach, expect, test, vi } from 'vitest'
import type { Platform, ProjectInfo_Serialize } from '@/bindings'
import { setBackend, type Commands } from '@/lib/api'
import { ImportDialog } from './ImportDialog'

afterEach(cleanup)

const project: ProjectInfo_Serialize = {
  id: 'p1',
  name: 'New',
  path: '/tmp/New.l10nkit',
  source_locale: 'en',
  locales: ['en'],
  namespaces: [{ id: 'ns1', name: 'New', files: {}, keys: 0 }],
  read_only: false,
  shared: false,
  can_undo: false,
  can_redo: false,
  ai_instructions: '',
}

test('downloads a template for the chosen platform and offers to import it', async () => {
  const downloadTemplate = vi.fn(async (platform: Platform, parent: string) => ({
    folder: `${parent}/L10nKit Android template`,
    files: ['values/strings.xml', 'values-fr/strings.xml', 'README.txt'],
    platform,
  }))
  setBackend({
    commands: { importFolders: async () => [], downloadTemplate } as unknown as Commands,
    listen: () => () => {},
    pickFolder: async () => '/Users/me/Desktop',
  })
  render(<ImportDialog open onOpenChange={() => {}} project={project} preset={null} />)
  fireEvent.change(screen.getByLabelText('Platform'), { target: { value: 'android' } })
  fireEvent.click(screen.getByRole('button', { name: /Download template/ }))
  expect(await screen.findByText('/Users/me/Desktop/L10nKit Android template')).toBeTruthy()
  expect(downloadTemplate).toHaveBeenCalledWith('android', '/Users/me/Desktop')
  expect(screen.getByText('values-fr/strings.xml')).toBeTruthy()
  fireEvent.click(screen.getByRole('button', { name: 'Try importing it' }))
  expect((screen.getByLabelText('Folder') as HTMLInputElement).value).toBe('/Users/me/Desktop/L10nKit Android template')
  // Switching platform hides the other platform's result.
  fireEvent.change(screen.getByLabelText('Platform'), { target: { value: 'ios' } })
  expect(screen.queryByText('Template saved')).toBeNull()
})

test('a spreadsheet is picked as a file, filtered to spreadsheet types', async () => {
  const pickFolder = vi.fn(async () => '/never')
  const pickFile = vi.fn(async () => '/Users/me/Downloads/strings.xlsx')
  const importPreview = vi.fn(async (platform: Platform) => ({
    platform,
    files: 1,
    source_locale: 'en',
    new_locales: [],
    namespaces: [{ file: 'strings', namespace: 'New', new_namespace: false, keys: 4, new_keys: 4, new_values: 6, changed_values: 0, unchanged_values: 0 }],
    warnings: [],
  }))
  setBackend({
    commands: { importFolders: async () => [['sheet', '/Users/me/old.csv']], importPreview } as unknown as Commands,
    listen: () => () => {},
    pickFolder,
    pickFile,
  })
  render(<ImportDialog open onOpenChange={() => {}} project={project} preset={null} />)
  fireEvent.change(screen.getByLabelText('Platform'), { target: { value: 'sheet' } })
  // The last file for this project is remembered.
  await waitFor(() => expect((screen.getByLabelText('File') as HTMLInputElement).value).toBe('/Users/me/old.csv'))
  fireEvent.click(screen.getByRole('button', { name: /Browse/ }))
  await waitFor(() => expect((screen.getByLabelText('File') as HTMLInputElement).value).toBe('/Users/me/Downloads/strings.xlsx'))
  expect(pickFile).toHaveBeenCalledWith('Choose the spreadsheet', ['csv', 'xlsx', 'xls', 'ods'], '/Users/me/old.csv')
  expect(pickFolder).not.toHaveBeenCalled()
  fireEvent.click(screen.getByRole('button', { name: 'Preview' }))
  expect(await screen.findByText(/1 file read from Spreadsheet/)).toBeTruthy()
  expect(importPreview).toHaveBeenCalledWith('sheet', '/Users/me/Downloads/strings.xlsx', null)
})
