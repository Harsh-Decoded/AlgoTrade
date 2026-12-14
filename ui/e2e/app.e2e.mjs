// End-to-end test (brief ALG-3 test plan): the built desktop app, started through tauri-driver on its own throwaway
// database, data folder and port, receives one alert and shows its row on the Dashboard with the decision id.
//
// Run it with "just e2e", which builds the app first. Needs "just db-up", tauri-driver ("cargo install tauri-driver
// --locked") and, on Linux, WebKitWebDriver on PATH (package webkit2gtk-driver or the WebKitGTK build). The WebDriver
// calls are plain HTTP (W3C WebDriver), so the test needs no npm package. It never talks to a broker.
import assert from 'node:assert/strict'
import { execFileSync, spawn } from 'node:child_process'
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { createServer } from 'node:net'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'
import { after, before, test } from 'node:test'

const ROOT = resolve(import.meta.dirname, '../..')
const APP = join(ROOT, 'target', 'debug', process.platform === 'win32' ? 'desktop.exe' : 'desktop')
const WAIT_MS = 30_000
/** Brief ALG-3 acceptance: the alert shows with its decision id within 1 s. */
const ROW_WITHIN_MS = 1_000

/** A free loopback port, asked from the operating system. */
function freePort() {
  return new Promise((done, fail) => {
    const server = createServer()
    server.once('error', fail)
    server.listen(0, '127.0.0.1', () => {
      const { port } = server.address()
      server.close(() => done(port))
    })
  })
}

function devtool(...args) {
  return execFileSync('cargo', ['run', '-q', '-p', 'devtool', '--', ...args], { cwd: ROOT, encoding: 'utf8' }).trim()
}

const sleep = (ms) => new Promise((done) => setTimeout(done, ms))

/** Calls `check` until it returns something truthy, and returns that; fails with `what` after `ms`. */
async function waitFor(what, check, ms = WAIT_MS) {
  const end = Date.now() + ms
  let last
  while (Date.now() < end) {
    try {
      const value = await check()
      if (value) return value
    } catch (error) {
      last = error
    }
    await sleep(50)
  }
  throw new Error(`timed out after ${ms} ms waiting for ${what}${last ? ` (last error: ${last.message})` : ''}`)
}

/** The start of the last finished one-minute candle, in IST with its offset, as TradingView sends it. */
function lastClosedMinuteIst() {
  const ist = new Date(Math.floor(Date.now() / 60_000) * 60_000 - 60_000 + 330 * 60_000)
  return `${ist.toISOString().slice(0, 16)}:00+05:30`
}

/** A minimal W3C WebDriver client for one session. */
function webdriver(port) {
  const base = `http://127.0.0.1:${port}`
  async function call(method, path, body) {
    const response = await fetch(base + path, {
      method,
      headers: { 'content-type': 'application/json' },
      body: body === undefined ? undefined : JSON.stringify(body),
      signal: AbortSignal.timeout(WAIT_MS),
    })
    const json = await response.json()
    if (!response.ok) throw new Error(`WebDriver ${method} ${path}: ${json.value?.message ?? response.status}`)
    return json.value
  }
  let session = null
  return {
    ready: () => call('GET', '/status').then((value) => value?.ready !== false),
    async start(application) {
      const value = await call('POST', '/session', { capabilities: { alwaysMatch: { 'tauri:options': { application } } } })
      session = value.sessionId
    },
    /** Runs a script in the app's page and returns its result. */
    script: (source) => call('POST', `/session/${session}/execute/sync`, { script: source, args: [] }),
    async stop() {
      if (session) await call('DELETE', `/session/${session}`).catch(() => {})
      session = null
    },
  }
}

const pageText = 'return document.body.innerText'
const lightLabels = "return [...document.querySelectorAll('header [role=img]')].map((e) => e.getAttribute('aria-label'))"

let driver
let browser
let database
let dataDir
let receiverPort

before(async () => {
  assert.ok(existsSync(APP), `no app at ${APP}: run "just e2e", which builds it first`)
  const secret = process.env.APP_DEMO_SECRET
  assert.ok(secret && process.env.APP_DB_PASSWORD, 'APP_DEMO_SECRET and APP_DB_PASSWORD come from .env: run "just setup", then "just e2e"')

  database = devtool('test-db', 'create')
  receiverPort = await freePort()
  dataDir = mkdtempSync(join(tmpdir(), 'app-e2e-'))
  const example = readFileSync(join(ROOT, 'config', 'settings.example.toml'), 'utf8')
  const settings = example.replace('name = "trading"', `name = "${database}"`).replace('port = 8443', `port = ${receiverPort}`)
  assert.notEqual(settings, example)
  writeFileSync(join(dataDir, 'settings.toml'), settings)

  const [driverPort, nativePort] = [await freePort(), await freePort()]
  driver = spawn('tauri-driver', ['--port', String(driverPort), '--native-port', String(nativePort)], {
    env: { ...process.env, APP_DATA_DIR: dataDir },
    stdio: ['ignore', 'ignore', 'inherit'],
  })
  const spawnError = new Promise((_, fail) => driver.once('error', (e) => fail(new Error(`cannot start tauri-driver: ${e.message}`))))
  browser = webdriver(driverPort)
  await Promise.race([waitFor('tauri-driver', () => browser.ready()), spawnError])
  await browser.start(APP)
})

after(async () => {
  await browser?.stop()
  driver?.kill()
  if (database) devtool('test-db', 'drop', database)
  if (dataDir) rmSync(dataDir, { recursive: true, force: true })
})

test('an alert sent to the running app shows on the Dashboard with its decision id within 1 s', async (t) => {
  // First start: paper mode, an empty alerts card naming the receiver, and the TradingView light listening.
  await waitFor('the empty Dashboard', async () => (await browser.script(pageText)).includes('No alerts yet'))
  const text = await browser.script(pageText)
  assert.match(text, /PAPER/)
  assert.match(text, new RegExp(`127\\.0\\.0\\.1:${receiverPort}`))
  const lights = await browser.script(lightLabels)
  assert.ok(lights.some((label) => label.startsWith(`TradingView: listening on 127.0.0.1:${receiverPort}`)), lights.join(' | '))

  const sentAt = Date.now()
  const response = await fetch(`http://127.0.0.1:${receiverPort}/hooks/tradingview`, {
    method: 'POST',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify({
      strategy: 'DEMO',
      instrument: 'NIFTY',
      side: 'Long',
      candle_time: lastClosedMinuteIst(),
      secret: process.env.APP_DEMO_SECRET,
    }),
    signal: AbortSignal.timeout(5_000),
  })
  assert.equal(response.status, 200)
  const reply = await response.json()
  assert.equal(reply.result, 'accepted')
  const ref = `D-${reply.decision_id}`

  const row = await waitFor(`the row for ${ref}`, () =>
    browser.script(`return [...document.querySelectorAll('tbody tr')].map((r) => r.innerText).find((t) => t.includes('${ref}')) ?? null`),
  )
  const shownAfterMs = Date.now() - sentAt
  assert.match(row, /DEMO/)
  assert.match(row, /NIFTY/)
  assert.match(row, /Long/)
  assert.ok(shownAfterMs <= ROW_WITHIN_MS, `the row showed after ${shownAfterMs} ms`)
  assert.match(await browser.script(pageText), new RegExp(`Latest\\s+[^\\n]*${ref}`))
  t.diagnostic(`row shown ${shownAfterMs} ms after sending`)
})
