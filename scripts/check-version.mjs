// Fails when the version in package.json, apps/desktop/package.json and Cargo.toml disagree.
// tauri.conf.json reads its version from apps/desktop/package.json.
// Usage: node scripts/check-version.mjs [v1.2.3]   (optionally also checks a tag)
import { readFileSync } from 'node:fs'

const read = (f) => readFileSync(new URL(`../${f}`, import.meta.url), 'utf8')
const versions = {
  'package.json': JSON.parse(read('package.json')).version,
  'apps/desktop/package.json': JSON.parse(read('apps/desktop/package.json')).version,
  'Cargo.toml': /\[workspace\.package\][^[]*?version\s*=\s*"([^"]+)"/.exec(read('Cargo.toml'))?.[1],
}
const tag = process.argv[2]
if (tag) versions[`tag ${tag}`] = tag.replace(/^v/, '')

const distinct = new Set(Object.values(versions))
if (distinct.size !== 1) {
  for (const [file, v] of Object.entries(versions)) console.error(`  ${file}: ${v}`)
  console.error('::error::Versions disagree. Bump them together before tagging.')
  process.exit(1)
}
console.log(`Version ${[...distinct][0]}`)
