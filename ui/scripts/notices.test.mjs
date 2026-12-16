import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { afterEach, describe, expect, it } from 'vitest'
import { licenceFiles, postgresPart } from './notices.mjs'

let folders = []

function folderWith(files) {
  const folder = mkdtempSync(join(tmpdir(), 'notices-'))
  folders.push(folder)
  for (const [name, text] of Object.entries(files)) {
    mkdirSync(join(folder, name, '..'), { recursive: true })
    writeFileSync(join(folder, name), text)
  }
  return folder
}

afterEach(() => {
  for (const folder of folders) rmSync(folder, { recursive: true, force: true })
  folders = []
})

describe('third-party notices (brief ALG-10 rule E1)', () => {
  it('takes the licence files of a package and leaves its other files out', () => {
    const folder = folderWith({
      'LICENSE.md': 'MIT text\n',
      'licence': 'British spelling\n',
      'NOTICE.txt': 'notice\n',
      'COPYING': 'copying\n',
      'README.md': 'readme\n',
      'licensed-by.js': 'code\n',
    })
    expect(licenceFiles(folder).map(([name]) => name)).toEqual(['COPYING', 'LICENSE.md', 'NOTICE.txt', 'licence'])
    expect(licenceFiles(join(folder, 'missing'))).toEqual([])
  })

  it("puts PostgreSQL's licence first and every kept library licence after it", () => {
    const folder = folderWith({
      COPYRIGHT: 'PostgreSQL Database Management System\n',
      'licences/libiconv.txt': 'LGPL text\n',
      'licences/LICENSE-openssl.txt': 'Apache text\n',
    })
    const part = postgresPart(folder)
    expect(part.indexOf('PostgreSQL Database Management System')).toBeLessThan(part.indexOf('Apache text'))
    expect(part).toContain('LICENSE-openssl.txt\n\nApache text')
    expect(part).toContain('libiconv.txt\n\nLGPL text')
  })

  it('has no library section when PostgreSQL comes without other libraries (the Linux build)', () => {
    const part = postgresPart(folderWith({ COPYRIGHT: 'PostgreSQL Database Management System\n' }))
    expect(part).not.toContain('Licences of the libraries')
  })
})
