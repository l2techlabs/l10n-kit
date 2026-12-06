import { cleanup, render, screen } from '@testing-library/react'
import { afterEach, expect, test } from 'vitest'
import App from './App'
import { setBackend } from './lib/api'
import { createMockBackend } from './mock/backend'

afterEach(cleanup)

test('opens the demo project from the mock backend', async () => {
  setBackend(createMockBackend())
  render(<App />)
  expect(await screen.findByRole('grid', { name: 'Translation keys' }, { timeout: 3000 })).toBeTruthy()
  expect(screen.getByRole('button', { name: /All namespaces/ })).toBeTruthy()
  expect(screen.getByRole('button', { name: 'Export' })).toBeTruthy()
})
