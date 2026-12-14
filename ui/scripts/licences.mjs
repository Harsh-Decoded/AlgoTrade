// Licence check for every npm package in the UI's lockfile (standard 7.1 and 7.4; decisions 0015, 0024, 0025), run by
// "just check". No dependencies: package-lock.json records each package's declared licence as an SPDX expression. A
// package whose licence is outside the policy, or that declares none, fails the check and is listed with the reason.
import { readFileSync } from 'node:fs'
import { pathToFileURL } from 'node:url'

// Standard 7.1, "allowed without asking". Unicode-3.0 and Unicode-DFS-2016 are the Unicode licence, PSF-2.0 and
// Python-2.0 the Python Software Foundation licence. Decision 0025 lets another licence join only if it allows
// commercial use without forcing our own code open: never a copyleft or non-commercial one.
const ALLOWED = new Set([
  'MIT', 'Apache-2.0', 'BSD-2-Clause', 'BSD-3-Clause', 'ISC', 'Zlib', 'PostgreSQL', 'PSF-2.0', 'Python-2.0',
  'Unicode-3.0', 'Unicode-DFS-2016', 'BSL-1.0', 'CC0-1.0', 'Unlicense', '0BSD',
])

// Licences allowed for the named packages only, each with the decision that allows it. `buildTimeOnly` packages were
// allowed because the app does not ship them: the check fails if one of them becomes part of the app.
const EXCEPTIONS = [
  {
    licence: 'MPL-2.0',
    packages: /^lightningcss(-[a-z0-9-]+)?$/,
    why: 'decision 0015: unmodified transitive build tool of Vite and Tailwind, not shipped in the app',
  },
  {
    licence: 'OFL-1.1',
    packages: /^@fontsource\/(inter|roboto-mono)$/,
    why: 'decision 0024: the Inter and Roboto Mono fonts shipped in the app; their licence goes into the NOTICE file',
  },
  {
    licence: 'CC-BY-4.0',
    packages: /^caniuse-lite$/,
    buildTimeOnly: true,
    why: 'decision 0024: browser support data read while building, not shipped',
  },
  {
    licence: 'BlueOak-1.0.0',
    packages: /^(isexe|minimatch)$/,
    buildTimeOnly: true,
    why: 'decision 0024: used by the shadcn command line tool while building, not shipped',
  },
]

/** Splits an SPDX expression into words and brackets. */
function tokens(expression) {
  return expression.replaceAll('(', ' ( ').replaceAll(')', ' ) ').trim().split(/\s+/)
}

/**
 * Whether an SPDX expression can be met with licences the policy allows for this package (`{ name, shipped }`): one
 * side of an OR, both sides of an AND. "WITH <exception>" adds a permission to a licence, so it is judged by the
 * licence.
 */
export function isAllowed(expression, { name, shipped }) {
  const words = tokens(expression)
  let at = 0
  const allowedId = (id) => {
    const bare = id.replace(/\+$/, '')
    return (
      ALLOWED.has(bare) ||
      EXCEPTIONS.some((e) => e.licence === bare && e.packages.test(name) && !(e.buildTimeOnly && shipped))
    )
  }
  const atom = () => {
    if (words[at] === '(') {
      at += 1
      const value = anyOf()
      if (words[at] !== ')') throw new Error(`unbalanced brackets in "${expression}"`)
      at += 1
      return value
    }
    const id = words[at]
    if (id === undefined || id === ')' || /^(AND|OR|WITH)$/i.test(id)) throw new Error(`cannot read "${expression}"`)
    at += 1
    if (words[at]?.toUpperCase() === 'WITH') at += 2
    return allowedId(id)
  }
  const allOf = () => {
    let value = atom()
    while (words[at]?.toUpperCase() === 'AND') {
      at += 1
      value = atom() && value
    }
    return value
  }
  const anyOf = () => {
    let value = allOf()
    while (words[at]?.toUpperCase() === 'OR') {
      at += 1
      value = allOf() || value
    }
    return value
  }
  const value = anyOf()
  if (at !== words.length) throw new Error(`cannot read "${expression}"`)
  return value
}

/** Every package in a lockfile (version 2 or 3) with its declared licence. Our own root package is left out. */
export function packagesOf(lock) {
  return Object.entries(lock.packages ?? {})
    .filter(([path]) => path !== '')
    .map(([path, entry]) => ({
      name: path.slice(path.lastIndexOf('node_modules/') + 'node_modules/'.length),
      version: entry.version ?? '?',
      licence: typeof entry.license === 'string' ? entry.license : null,
      shipped: !entry.dev,
    }))
}

/** The packages that break the policy, each with the reason. */
export function problemsOf(packages) {
  const problems = []
  for (const p of packages) {
    if (p.licence === null) {
      problems.push({ ...p, reason: 'declares no licence' })
      continue
    }
    try {
      if (isAllowed(p.licence, p)) continue
      const reason =
        p.shipped && isAllowed(p.licence, { ...p, shipped: false })
          ? `${p.licence} is allowed for this package only while the app does not ship it`
          : `${p.licence} is not in the licence policy`
      problems.push({ ...p, reason })
    } catch (error) {
      problems.push({ ...p, reason: error.message })
    }
  }
  return problems
}

function main() {
  const lockPath = new URL('../package-lock.json', import.meta.url)
  const packages = packagesOf(JSON.parse(readFileSync(lockPath, 'utf8')))
  const counts = new Map()
  for (const p of packages) counts.set(p.licence ?? '(none)', (counts.get(p.licence ?? '(none)') ?? 0) + 1)
  const summary = [...counts].sort((a, b) => b[1] - a[1]).map(([licence, n]) => `${licence} ${n}`).join(', ')
  const problems = problemsOf(packages)
  if (problems.length === 0) {
    console.log(`licences ok: ${packages.length} npm packages (${summary})`)
    return
  }
  console.error(`licences: ${problems.length} of ${packages.length} npm packages break the policy (standard 7.1):`)
  for (const p of problems) {
    console.error(`  ${p.name}@${p.version} (${p.shipped ? 'shipped in the app' : 'build-time only'}): ${p.reason}`)
  }
  console.error('Ask the owner before allowing a licence; record the answer as a decision and add it to EXCEPTIONS.')
  process.exitCode = 1
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) main()
