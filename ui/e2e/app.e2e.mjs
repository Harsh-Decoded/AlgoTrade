// End-to-end tests: the built desktop app, started through tauri-driver on its own throwaway database, data folder
// and port. It receives one alert and shows its row on the Dashboard with the decision id (brief ALG-3 test plan),
// Market Data is set up on its screen against the pretend XTS (brief ALG-5 test plan), with the keys in memory only,
// and the live prices show in the Spot prices card and the header, and Check now runs every check (part 5c).
//
// Run them with "just e2e", which builds the app and the pretend XTS first. Needs "just db-up", tauri-driver ("cargo
// install tauri-driver --locked") and, on Linux, WebKitWebDriver on PATH (package webkit2gtk-driver or the WebKitGTK
// build). The WebDriver calls are plain HTTP (W3C WebDriver), so the tests need no npm package. They never talk to a
// broker: the pretend XTS has made-up prices and its own made-up key.
import assert from 'node:assert/strict'
import { execFileSync, spawn } from 'node:child_process'
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { createServer } from 'node:net'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'
import { after, before, test } from 'node:test'

const ROOT = resolve(import.meta.dirname, '../..')
const EXE = process.platform === 'win32' ? '.exe' : ''
const APP = join(ROOT, 'target', 'debug', `desktop${EXE}`)
const FAKE_XTS = join(ROOT, 'target', 'debug', `fake-xts${EXE}`)
/** The pretend XTS's own made-up key and secret (tests/fake-xts). */
const FAKE_KEY = 'pretend-key'
const FAKE_SECRET = 'pretend-secret'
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
    script: (source, args = []) => call('POST', `/session/${session}/execute/sync`, { script: source, args }),
    /** Types into the element `css` finds, as a person would. */
    async type(css, text) {
      const found = await call('POST', `/session/${session}/element`, { using: 'css selector', value: css })
      await call('POST', `/session/${session}/element/${Object.values(found)[0]}/value`, { text })
    },
    async stop() {
      if (session) await call('DELETE', `/session/${session}`).catch(() => {})
      session = null
    },
  }
}

const pageText = 'return document.body.innerText'
const headerText = "return document.querySelector('[data-region=topbar]').innerText"
const dialogText = "return document.querySelector('[role=dialog]')?.innerText ?? ''"
const lightLabels = "return [...document.querySelectorAll('header [role=img]')].map((e) => e.getAttribute('aria-label'))"
/** Opens the page with this Ctrl number (Ctrl 2 Market Data, Ctrl 3 Instruments). */
const openPage = (digit) =>
  browser.script(`window.dispatchEvent(new KeyboardEvent('keydown', { key: '${digit}', code: 'Digit${digit}', ctrlKey: true, bubbles: true }))`)
/** Presses the enabled button with exactly this label; false when there is none. */
const pressButton = (label) =>
  browser.script("const b = [...document.querySelectorAll('button')].find((e) => e.innerText.trim() === arguments[0] && !e.disabled); b?.click(); return !!b", [label])

let driver
let browser
let database
let dataDir
let receiverPort
let fakeXts
let fakeXtsPort

before(async () => {
  assert.ok(existsSync(APP), `no app at ${APP}: run "just e2e", which builds it first`)
  const secret = process.env.APP_DEMO_SECRET
  assert.ok(secret && process.env.APP_DB_PASSWORD, 'APP_DEMO_SECRET and APP_DB_PASSWORD come from .env: run "just setup", then "just e2e"')

  assert.ok(existsSync(FAKE_XTS), `no pretend XTS at ${FAKE_XTS}: run "just e2e", which builds it first`)
  fakeXtsPort = await freePort()
  fakeXts = spawn(FAKE_XTS, ['--port', String(fakeXtsPort)], { stdio: ['ignore', 'ignore', 'inherit'] })
  database = devtool('test-db', 'create')
  receiverPort = await freePort()
  dataDir = mkdtempSync(join(tmpdir(), 'app-e2e-'))
  const example = readFileSync(join(ROOT, 'config', 'settings.example.toml'), 'utf8')
  // the keys of the pretend XTS stay in memory: the test never writes to this computer's key store
  const settings = example
    .replace('name = "trading"', `name = "${database}"`)
    .replace('port = 8443', `port = ${receiverPort}`)
    .replace('key_store = "system"', 'key_store = "memory"')
  assert.ok(settings.includes(database) && settings.includes(String(receiverPort)) && settings.includes('key_store = "memory"'))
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
  fakeXts?.kill()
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

test('Market Data set up on its screen against the pretend XTS: logged in, streaming, the keys never shown, and the Instruments page', async (t) => {
  await openPage(2)
  await waitFor('the Market Data set-up form', async () => (await browser.script(pageText)).includes('Set up Market Data'))
  await browser.type('#md-server', `http://127.0.0.1:${fakeXtsPort}`)
  await browser.type('#md-key', FAKE_KEY)
  await browser.type('#md-secret', FAKE_SECRET)
  assert.ok(await pressButton('Test and connect'), 'the set-up form has its Test and connect button')

  // Logged in and streaming the header's spots; today's list is in use, waiting for 08:30 or not needed today
  const listState = /Today’s instrument list\s+Status\s+(In use|Waiting|Not needed|Missing)/
  let last = ''
  const text = await waitFor('logged in, streaming, and the list settled', async () => {
    last = await browser.script(pageText)
    return /Status\s+Logged in/.test(last) && /Stream\s+Status\s+Connected/.test(last) && listState.test(last) ? last : null
  }).catch((error) => {
    t.diagnostic(`the page said: ${last}`)
    throw error
  })
  assert.doesNotMatch(text, new RegExp(`${FAKE_KEY}|${FAKE_SECRET}`), 'the key and secret are never shown')
  assert.match(text, /Connection log[\s\S]*Logged in/)
  const data = (await browser.script(lightLabels)).find((label) => label.startsWith('Market Data:'))
  assert.ok(data && data !== 'Market Data: not set up', String(data))

  await openPage(3)
  const list = listState.exec(text)[1]
  if (list === 'In use') {
    await waitFor('the instrument list', async () => (await browser.script(pageText)).includes('Instruments with options'))
    await browser.script("[...document.querySelectorAll('tbody button')].find((b) => b.innerText.trim() === 'NIFTY').click()")
    await waitFor('NIFTY’s details', async () => /NIFTY\s+NSE F&O/.test(await browser.script(pageText)))
    assert.ok(await pressButton('Pick to trade'), 'NIFTY can be picked')
    await waitFor('NIFTY picked', async () => /Unpick/.test(await browser.script(pageText)))
    t.diagnostic('today’s list in use: NIFTY picked')
  } else {
    await waitFor('the wait for today’s list', async () => (await browser.script(pageText)).includes('Today’s instrument list is not here yet'))
    t.diagnostic(`today’s list: ${list} (the pick is checked when the test runs on a trading day after 08:30 IST)`)
  }
})

test('Live prices: the spot prices card and the header tickers, and Check now runs every check', async (t) => {
  await openPage(2)
  let last = ''
  // The spots' first prices can come from a quote before the stream's first tick, so both are waited for.
  await waitFor('NIFTY 50 and SENSEX in the Spot prices card, and the stream’s last tick', async () => {
    last = await browser.script(pageText)
    return (
      /Spot prices[\s\S]*NIFTY 50\s+NSE index\s+[\d,]+\.\d\d[\s\S]*SENSEX\s+BSE index\s+[\d,]+\.\d\d/.test(last) &&
      /Last tick\s+\d\d:\d\d:\d\d\.\d{3}\s+IST/.test(last)
    )
  }).catch((error) => {
    t.diagnostic(`the page said: ${last}`)
    throw error
  })
  const header = await waitFor('prices in the header', async () => {
    const text = await browser.script(headerText)
    return /NIFTY 50\s+[\d,]+\.\d\d\s+[+−]?\d+\.\d\d%/.test(text) ? text : null
  })
  assert.match(header, /SENSEX\s+[\d,]+\.\d\d/)

  assert.ok(await pressButton('Check now'), 'the header has Check now')
  const dialog = await waitFor('the check results', async () => {
    const text = await browser.script(dialogText)
    return /Checked at \d\d:\d\d:\d\d IST\./.test(text) ? text : null
  })
  for (const check of ['Session', 'Stream', 'Subscriptions', 'Last tick', 'Today’s list', 'Trading calendar', 'PC clock']) {
    assert.match(dialog, new RegExp(`${check}\\s+(Pass|Warning|Fail|Not checked)`), `${check} has a result`)
  }
  assert.match(dialog, /Session\s+Pass/)
  assert.match(dialog, /Took \d+\.\d s/)
  t.diagnostic(dialog.match(/Checked at[^\n]*/)?.[0] ?? dialog)
  assert.ok(await pressButton('Close'), 'the dialog closes')
  await waitFor('the dialog closed', async () => (await browser.script(dialogText)) === '')
})

