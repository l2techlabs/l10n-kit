// Prints the Tauri updater manifest (latest.json) for a release, from the signed update artifacts
// in a folder. Used by .github/workflows/release.yml after `tauri signer sign`.
// Usage: node scripts/latest-json.mjs v1.2.3 release/ > release/latest.json
import { existsSync, readFileSync } from 'node:fs'
import { join } from 'node:path'

const [tag, dir = 'release'] = process.argv.slice(2)
const version = tag?.replace(/^v/, '')
if (!version) {
  console.error('Usage: node scripts/latest-json.mjs v1.2.3 [dir]')
  process.exit(1)
}
const repo = process.env.GITHUB_REPOSITORY || 'l2techlabs/l10n-kit'
const base = `https://github.com/${repo}/releases/download/${tag}`

// Updater platform key → artifact file name (each has a matching .sig).
const artifacts = {
  'darwin-aarch64': 'L10nKit-arm64.app.tar.gz',
  'darwin-x86_64': 'L10nKit-x64.app.tar.gz',
  'windows-x86_64': 'L10nKit-Setup.exe',
  'linux-x86_64': 'L10nKit-x86_64.AppImage',
}

const platforms = {}
for (const [key, file] of Object.entries(artifacts)) {
  const sig = join(dir, `${file}.sig`)
  if (!existsSync(sig)) {
    console.error(`Missing ${sig}: every update artifact must be signed.`)
    process.exit(1)
  }
  platforms[key] = { signature: readFileSync(sig, 'utf8').trim(), url: `${base}/${file}` }
}

console.log(
  JSON.stringify(
    { version, notes: `See https://github.com/${repo}/releases/tag/${tag}`, pub_date: new Date().toISOString(), platforms },
    null,
    2,
  ),
)
