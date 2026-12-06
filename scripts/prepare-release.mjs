// Prepares a release: works out the next version, writes it everywhere the version lives, turns the
// CHANGELOG's "Unreleased" notes into that version's section, then commits and tags.
//
// Usage: npm run release:prepare -- [patch|minor|major] [--dry-run]
//   The current version is released as is when it has no tag yet (the first release); otherwise
//   it is bumped (default: patch). Push afterwards with: git push origin main vX.Y.Z
import { execFileSync } from 'node:child_process'
import { readFileSync, writeFileSync } from 'node:fs'

const root = new URL('../', import.meta.url)
const read = (f) => readFileSync(new URL(f, root), 'utf8')
const args = process.argv.slice(2)
const dryRun = args.includes('--dry-run')
const bump = args.find((a) => !a.startsWith('--')) ?? 'patch'
if (!['patch', 'minor', 'major'].includes(bump)) fail(`Unknown bump "${bump}": use patch, minor or major.`)

function fail(message) {
  console.error(message)
  process.exit(1)
}
const git = (...a) => execFileSync('git', a, { cwd: root, encoding: 'utf8' }).trim()

// ---- version ----
const current = JSON.parse(read('package.json')).version
if (!/^\d+\.\d+\.\d+$/.test(current)) fail(`package.json version "${current}" is not x.y.z`)
try {
  git('fetch', '--tags', '--quiet', 'origin')
} catch {
  console.warn('Could not fetch tags from origin; using local tags.')
}
const tags = new Set(git('tag', '--list', 'v*').split('\n').filter(Boolean))
let next = current
if (tags.has(`v${current}`)) {
  const [ma, mi, pa] = current.split('.').map(Number)
  next = bump === 'major' ? `${ma + 1}.0.0` : bump === 'minor' ? `${ma}.${mi + 1}.0` : `${ma}.${mi}.${pa + 1}`
}
const tag = `v${next}`
if (tags.has(tag)) fail(`${tag} already exists.`)
if (!dryRun && git('status', '--porcelain', '--untracked-files=no') !== '')
  fail('Commit or stash your changes first: the release commit should only contain the version bump.')

// ---- CHANGELOG ----
let changelog = read('CHANGELOG.md')
const today = new Date().toISOString().slice(0, 10)
const section = new RegExp(`^## \\[${next.replace(/\./g, '\\.')}\\]`, 'm')
if (!section.test(changelog)) {
  const m = /^## \[Unreleased\][^\n]*\n([\s\S]*?)(?=^## \[|(?![\s\S]))/m.exec(changelog)
  if (!m) fail('CHANGELOG.md has no "## [Unreleased]" section.')
  if (!m[1].trim()) fail('Nothing to release: the "Unreleased" section of CHANGELOG.md is empty. Add notes first.')
  changelog =
    changelog.slice(0, m.index) +
    `## [Unreleased]\n\n## [${next}] - ${today}\n\n${m[1].trim()}\n\n` +
    changelog.slice(m.index + m[0].length)
  changelog = changelog.replace(/\n{3,}$/, '\n\n').replace(/\n*$/, '\n')
}

// ---- files ----
const edits = new Map()
const setJsonVersion = (file) => {
  const text = read(file)
  edits.set(file, text.replace(/("version":\s*")[^"]+(")/, `$1${next}$2`))
}
setJsonVersion('package.json')
setJsonVersion('apps/desktop/package.json')

const lock = JSON.parse(read('package-lock.json'))
lock.version = next
for (const key of ['', 'apps/desktop']) if (lock.packages?.[key]) lock.packages[key].version = next
edits.set('package-lock.json', JSON.stringify(lock, null, 2) + '\n')

edits.set(
  'Cargo.toml',
  read('Cargo.toml').replace(/(\[workspace\.package\][^[]*?version\s*=\s*")[^"]+(")/, `$1${next}$2`),
)
const crates = ['l10nkit', 'l10nkit-core', 'l10nkit-formats', 'l10nkit-ai']
for (const file of ['Cargo.lock', 'fuzz/Cargo.lock']) {
  let text = read(file)
  for (const c of crates)
    text = text.replace(new RegExp(`(name = "${c}"\\nversion = ")[^"]+(")`), `$1${next}$2`)
  edits.set(file, text)
}
edits.set('CHANGELOG.md', changelog)

console.log(current === next ? `Releasing ${tag} (first release of ${current}).` : `Releasing ${tag} (${bump} bump from ${current}).`)
for (const [file, text] of edits) {
  if (text !== read(file)) console.log(`  update ${file}`)
}
if (dryRun) {
  console.log('Dry run: nothing written.')
  process.exit(0)
}
for (const [file, text] of edits) writeFileSync(new URL(file, root), text)

execFileSync('node', ['scripts/check-version.mjs', tag], { cwd: root, stdio: 'inherit' })
execFileSync('node', ['scripts/release-notes.mjs', tag], { cwd: root, stdio: 'ignore' })

const changed = [...edits.keys()].filter((f) => git('status', '--porcelain', '--', f) !== '')
if (changed.length) {
  git('add', ...changed)
  git('commit', '-m', `Release ${tag}`)
}
git('tag', '-a', tag, '-m', `L10nKit ${next}`)
console.log(`\nCommitted and tagged ${tag}. Publish it with:\n  git push origin main ${tag}`)
