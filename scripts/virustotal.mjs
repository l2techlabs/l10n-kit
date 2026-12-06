// Uploads release installers to VirusTotal and prints a Markdown table of links to the scan results.
// Used by .github/workflows/release.yml. Needs a (free) VirusTotal API key in VT_API_KEY;
// without one it prints a notice and exits successfully, so releases never fail because of it.
// Usage: VT_API_KEY=… node scripts/virustotal.mjs release/*.dmg … > release/virustotal.md
import { createHash } from 'node:crypto'
import { readFileSync } from 'node:fs'
import { basename } from 'node:path'

const KEY = process.env.VT_API_KEY
const files = process.argv.slice(2)
// The free API allows 4 requests a minute; each file needs 2 (an upload URL, then the upload).
const PAUSE_MS = 16_000
const sleep = (ms) => new Promise((r) => setTimeout(r, ms))

if (!KEY) {
  console.error('::notice::VT_API_KEY is not set, so the VirusTotal scan was skipped.')
  process.exit(0)
}

async function vt(url, init = {}) {
  for (let attempt = 1; ; attempt++) {
    const res = await fetch(url, { ...init, headers: { 'x-apikey': KEY, ...init.headers } })
    if (res.status === 429 && attempt < 5) {
      await sleep(PAUSE_MS * attempt) // quota hit: back off and retry
      continue
    }
    if (!res.ok) throw new Error(`${url} → HTTP ${res.status}: ${(await res.text()).slice(0, 200)}`)
    return res.json()
  }
}

const rows = []
for (const [i, file] of files.entries()) {
  if (i > 0) await sleep(PAUSE_MS)
  const data = readFileSync(file)
  const sha256 = createHash('sha256').update(data).digest('hex')
  const name = basename(file)
  try {
    // Installers are bigger than 32 MB, so they go through a one-time upload URL.
    const { data: uploadUrl } = await vt('https://www.virustotal.com/api/v3/files/upload_url')
    await sleep(PAUSE_MS)
    const form = new FormData()
    form.append('file', new Blob([data]), name)
    await vt(uploadUrl, { method: 'POST', body: form })
    rows.push(`| ${name} | [View scan](https://www.virustotal.com/gui/file/${sha256}) |`)
    console.error(`Uploaded ${name} (${sha256.slice(0, 12)}…)`)
  } catch (err) {
    console.error(`::warning::VirusTotal upload failed for ${name}: ${err.message}`)
    rows.push(`| ${name} | scan unavailable |`)
  }
}

console.log(
  [
    '## VirusTotal scans',
    '',
    'Each installer was scanned by about 70 antivirus engines. Results can take a few minutes to appear.',
    '',
    '| File | Result |',
    '| --- | --- |',
    ...rows
  ].join('\n')
)
