// Prints the release notes for a tag from CHANGELOG.md: the "## [x.y.z]" section,
// with its "###" headings raised to "##", and a Full Changelog link.
// Exits with an error when the changelog has no section for that version.
// Usage: node scripts/release-notes.mjs v1.2.3 [path/to/CHANGELOG.md]
import { readFileSync } from 'node:fs'

const [tag, file = 'CHANGELOG.md'] = process.argv.slice(2)
const version = tag?.replace(/^v/, '')
if (!version) {
  console.error('Usage: node scripts/release-notes.mjs v1.2.3 [CHANGELOG.md]')
  process.exit(1)
}

const repo = process.env.GITHUB_REPOSITORY || 'l2techlabs/l10n-kit'
const lines = readFileSync(file, 'utf8').split(/\r?\n/)
const heading = /^## \[([^\]]+)\]/
const start = lines.findIndex((line) => heading.exec(line)?.[1] === version)
if (start === -1) {
  console.error(`CHANGELOG.md has no "## [${version}]" section. Add one before tagging ${tag}.`)
  process.exit(1)
}

let end = lines.findIndex((line, i) => i > start && (heading.test(line) || /^\[[^\]]+\]: /.test(line)))
if (end === -1) end = lines.length
const previous = heading.exec(lines[end] ?? '')?.[1]

const body = lines
  .slice(start + 1, end)
  .map((line) => line.replace(/^### /, '## '))
  .join('\n')
  .trim()
if (!body) {
  console.error(`The "## [${version}]" section of CHANGELOG.md is empty.`)
  process.exit(1)
}

const link = previous
  ? `https://github.com/${repo}/compare/v${previous}...v${version}`
  : `https://github.com/${repo}/commits/v${version}`
console.log(`${body}\n\n**Full Changelog**: ${link}`)
