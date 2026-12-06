import { cleanup, fireEvent, render, screen } from '@testing-library/react'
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
