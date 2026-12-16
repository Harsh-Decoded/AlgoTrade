// THIRD-PARTY-NOTICES.txt, the notices every installer carries (brief ALG-10 rule E1; resolves K-8). The Installers
// workflow makes it from the lock files at each release, so it cannot go stale. Parts, in order: PostgreSQL (its
// licence, and the licence files of the libraries that come with it on Windows), the npm packages built into the
// window, each with its licence text (the two fonts among them), then the Rust crates built into the app (cargo-about's
// output). No dependencies.
//
// Usage: node ui/scripts/notices.mjs --postgres DIR --rust FILE --out FILE
import { existsSync, readdirSync, readFileSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { pathToFileURL } from 'node:url'
import { parseArgs } from 'node:util'

import { packagesOf } from './licences.mjs'

const RULE = '-'.repeat(80)
const LICENCE_FILE = /^(licen[cs]e|copying|notice)([-._].*)?$/i

/** A heading underlined to its length. */
function heading(text) {
  return `${text}\n${'='.repeat(text.length)}\n`
}

/** The licence files a package folder holds, each as [file name, text]. */
export function licenceFiles(folder) {
  if (!existsSync(folder)) return []
  return readdirSync(folder, { withFileTypes: true })
    .filter((entry) => entry.isFile() && LICENCE_FILE.test(entry.name))
    .map((entry) => entry.name)
    .sort()
    .map((name) => [name, readFileSync(join(folder, name), 'utf8').trim()])
}

/** The npm part: every package the window ships (not the build tools), with its licence text. */
export function npmPart(uiFolder) {
  const lock = JSON.parse(readFileSync(join(uiFolder, 'package-lock.json'), 'utf8'))
  const paths = new Map(Object.entries(lock.packages ?? {}).map(([path, entry]) => [path, entry]))
  const shipped = packagesOf(lock)
    .filter((p) => p.shipped)
    .map((p) => ({ ...p, path: [...paths.keys()].find((path) => path.endsWith(`node_modules/${p.name}`) && paths.get(path).version === p.version) }))
    .sort((a, b) => a.name.localeCompare(b.name) || a.version.localeCompare(b.version))
  const parts = [heading("NPM PACKAGES BUILT INTO THE APP'S WINDOW"), `${shipped.length} packages.\n`]
  for (const p of shipped) {
    parts.push(RULE, `${p.name} ${p.version} (${p.licence ?? 'no licence declared'})`, '')
    const files = p.path ? licenceFiles(join(uiFolder, p.path)) : []
    if (files.length === 0) {
      parts.push(`The package carries no licence file; it declares the licence ${p.licence}.`, '')
    }
    for (const [, text] of files) parts.push(text, '')
  }
  return parts.join('\n')
}

/** The PostgreSQL part: its licence, and the licence files kept beside it (the Windows build's libraries). */
export function postgresPart(postgresFolder) {
  const parts = [
    heading('POSTGRESQL'),
    'The app carries PostgreSQL, under the PostgreSQL Licence:',
    '',
    readFileSync(join(postgresFolder, 'COPYRIGHT'), 'utf8').trim(),
    '',
  ]
  const licences = join(postgresFolder, 'licences')
  if (existsSync(licences)) {
    parts.push(RULE, 'Licences of the libraries that come with PostgreSQL in this installer:', '')
    for (const [name, text] of licenceFiles(licences).concat(otherFiles(licences))) {
      parts.push(RULE, name, '', text, '')
    }
  }
  return parts.join('\n')
}

/** Files in the kept licences folder whose names do not look like licence files (named after their library). */
function otherFiles(folder) {
  return readdirSync(folder, { withFileTypes: true })
    .filter((entry) => entry.isFile() && !LICENCE_FILE.test(entry.name))
    .map((entry) => entry.name)
    .sort()
    .map((name) => [name, readFileSync(join(folder, name), 'utf8').trim()])
}

function main() {
  const { values } = parseArgs({
    options: { postgres: { type: 'string' }, rust: { type: 'string' }, out: { type: 'string' } },
  })
  if (!values.postgres || !values.rust || !values.out) {
    throw new Error('usage: node ui/scripts/notices.mjs --postgres DIR --rust FILE --out FILE')
  }
  const root = new URL('../../', import.meta.url)
  const brand = JSON.parse(readFileSync(new URL('brand/brand.json', root), 'utf8'))
  const text = [
    heading('THIRD-PARTY NOTICES'),
    `${brand.product} carries the third-party software below, each under its own licence, whose text follows.`,
    '',
    postgresPart(values.postgres),
    npmPart(new URL('ui/', root).pathname.replace(/^\/([A-Za-z]:)/, '$1')),
    readFileSync(values.rust, 'utf8').trim(),
    '',
  ].join('\n')
  writeFileSync(values.out, text)
  console.log(`wrote ${values.out}: ${text.split('\n').length} lines`)
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) main()
