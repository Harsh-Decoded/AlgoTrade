import { describe, expect, it } from 'vitest'
import { isAllowed, problemsOf } from './licences.mjs'

const shipped = (name) => ({ name, shipped: true })
const buildTimeOnly = (name) => ({ name, shipped: false })

describe('npm licence policy (standard 7.1; decisions 0015, 0024, 0025)', () => {
  it('allows the standard licences for any package', () => {
    expect(isAllowed('MIT', shipped('any-package'))).toBe(true)
    expect(isAllowed('Apache-2.0 WITH LLVM-exception', shipped('any-package'))).toBe(true)
    expect(isAllowed('(MIT OR CC0-1.0)', shipped('any-package'))).toBe(true)
  })

  it('refuses copyleft and non-commercial licences, also as one side of AND', () => {
    expect(isAllowed('GPL-3.0-only', buildTimeOnly('any-package'))).toBe(false)
    expect(isAllowed('AGPL-3.0-or-later', buildTimeOnly('any-package'))).toBe(false)
    expect(isAllowed('CC-BY-NC-4.0', buildTimeOnly('any-package'))).toBe(false)
    expect(isAllowed('MIT AND GPL-2.0-only', shipped('any-package'))).toBe(false)
    expect(isAllowed('MIT OR GPL-2.0-only', shipped('any-package'))).toBe(true)
  })

  it('allows OFL-1.1 for the two named font packages only', () => {
    expect(isAllowed('OFL-1.1', shipped('@fontsource/inter'))).toBe(true)
    expect(isAllowed('OFL-1.1', shipped('@fontsource/roboto-mono'))).toBe(true)
    expect(isAllowed('OFL-1.1', shipped('@fontsource/roboto'))).toBe(false)
    expect(isAllowed('OFL-1.1', shipped('@fontsource/inter-tight'))).toBe(false)
  })

  it('allows CC-BY-4.0 and BlueOak-1.0.0 for the named packages only while the app does not ship them', () => {
    expect(isAllowed('CC-BY-4.0', buildTimeOnly('caniuse-lite'))).toBe(true)
    expect(isAllowed('BlueOak-1.0.0', buildTimeOnly('isexe'))).toBe(true)
    expect(isAllowed('BlueOak-1.0.0', buildTimeOnly('minimatch'))).toBe(true)
    expect(isAllowed('CC-BY-4.0', shipped('caniuse-lite'))).toBe(false)
    expect(isAllowed('BlueOak-1.0.0', shipped('minimatch'))).toBe(false)
    expect(isAllowed('BlueOak-1.0.0', buildTimeOnly('glob'))).toBe(false)
  })

  it('says why each failing package fails', () => {
    const problems = problemsOf([
      { name: 'caniuse-lite', version: '1.0.0', licence: 'CC-BY-4.0', shipped: true },
      { name: 'no-licence', version: '1.0.0', licence: null, shipped: false },
      { name: 'copyleft', version: '1.0.0', licence: 'GPL-3.0-only', shipped: false },
      { name: 'broken', version: '1.0.0', licence: 'MIT OR', shipped: false },
      { name: 'fine', version: '1.0.0', licence: 'MIT', shipped: true },
    ])
    expect(problems.map((p) => [p.name, p.reason])).toEqual([
      ['caniuse-lite', 'CC-BY-4.0 is allowed for this package only while the app does not ship it'],
      ['no-licence', 'declares no licence'],
      ['copyleft', 'GPL-3.0-only is not in the licence policy'],
      ['broken', 'cannot read "MIT OR"'],
    ])
  })
})
