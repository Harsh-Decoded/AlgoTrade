// End-to-end tests: the built desktop app, started through tauri-driver on its own throwaway database, data folder
// and port. It receives one alert and shows its row on the Dashboard with the decision id (brief ALG-3 test plan),
// Market Data is set up on its screen against the pretend XTS (brief ALG-5 test plan), with the keys in memory only;
// NIFTY is picked and its strikes subscribe within the broker's limits (brief ALG-15), the live prices show in the Spot
// prices card and the header, and Check now runs every check (part 5c). A client account is added, logs in with its key
// and secret with no login window, logs out and logs in again (brief ALG-6 part 6a, ALG-13); its "Log in by itself" is
// on from the start and is turned off in Edit without a new login (brief ALG-25); then the account switches to the
// broker's login page in Edit and logs in again through the login window on the pretend broker page. The login window
// is a private window, which WebDriver cannot reach on Linux, so the pretend page logs in by itself (fake-xts
// --auto-login) as a person would type: the test sees the app catch the broker's return. The
// Interactive API page then shows that account's margin, the broker's order book and positions from the pretend broker,
// the Dashboard's Interactive API signal says it is logged in, and Log out asks first (part 6b). On Strategies, ADC TF
// is added from its preset with a NIFTY alert; a message with a wrong secret code and one for an instrument without
// an alert are rejected and counted where they belong; the DEMO strategy is marked, and the Dashboard's Alert receiver
// signal says This PC only (brief ALG-7 part 7a). On TradingView alerts, the alert address is saved with its port, the
// certificate is got from the pretend certificate authority (tests/fake-acme, made-up certificates only), the header
// light and the Dashboard signal follow it, and the Received tab lists the earlier messages with their details, the
// secret code removed (part 7b). On Paper trading, CLIENT-04 gets its paper money; a DEMO run on NIFTY is started from
// New strategy run; in market hours on a trading day a Long message makes it hold both legs on paper (outside them the
// test says so and checks the run without fills); then Stop new orders and Square off everything stop it (ALG-8 part
// 8a). While the run holds both legs, Positions shows them in the run's group; afterwards Paper trading's All fills
// opens Trades, Orders and Trades list the run's four paper orders and fills with their decisions, Trade history shows
// the finished trade, its steps and the tie with the paper ledger, and its exit decision opens its whole chain in Logs
// and alerts, whose Orders of it lists only that decision's two orders; outside market hours the record screens say
// there is nothing yet (ALG-8 parts 8b and 8c). The bell counts the alerts not shown yet and its list holds DEMO's
// rejected BANKNIFTY messages; All alerts opens the Alerts tab, and the bell counts none once seen. The Event log has
// the paper run's Square off everything with its whole chain, the App log finds that decision's lines, the Audit log
// lists your entries, and Settings' Try an alert brings a test alert into the bell (part 8c).
//
// Run them with "just e2e", which builds the app, the pretend XTS and the pretend certificate authority first. Needs "just db-up", tauri-driver ("cargo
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
const FAKE_ACME = join(ROOT, 'target', 'debug', `fake-acme${EXE}`)
/** The alert domain of the test: the pretend certificate authority checks it on this computer, whatever its name. */
const ALERT_DOMAIN = 'alerts.yourdomain.example'
/** The pretend XTS's own made-up key and secret (tests/fake-xts). */
const FAKE_KEY = 'pretend-key'
const FAKE_SECRET = 'pretend-secret'
/** The pretend XTS's made-up Interactive API key and secret of its investor user PRETEND01. */
const FAKE_INTERACTIVE_KEY = 'pretend-interactive-key'
const FAKE_INTERACTIVE_SECRET = 'pretend-interactive-secret'
/** The product's name, as the screens show it (brand/brand.json, decision 0022). */
const PRODUCT = JSON.parse(readFileSync(join(ROOT, 'brand', 'brand.json'), 'utf8')).product
/** The pretend broker's balance of PRETEND01: its net margin available, as the app shows it. */
const FAKE_MARGIN = '₹5,74,999.50'
const WAIT_MS = 30_000
/** A picked instrument's strikes go in requests 10 s apart (rule P5): the header's spots first, then up to two for NIFTY. */
const STRIKES_WITHIN_MS = 45_000
/** The WebDriver key code of Enter. */
const ENTER = '\uE007'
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

/** The newest candle each strategy and instrument was sent for: a second message for the same candle is a duplicate. */
const sentCandles = new Map()

/**
 * Posts a strategy's message for the candle that just ended to the app's receiver, in the format of brief ALG-7 rule B2
 * (made-up side values), and returns the status and the reply.
 */
async function sendMessage({ strategy = 'DEMO', instrument = 'NIFTY', side = 'Long', secret = process.env.APP_DEMO_SECRET } = {}) {
  const candle = lastClosedMinuteIst()
  sentCandles.set(`${strategy}:${instrument}`, candle)
  const response = await fetch(`http://127.0.0.1:${receiverPort}/hooks/tradingview`, {
    method: 'POST',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify({
      strategy,
      instrument,
      side,
      previous_side: 'Flat',
      side_since: candle,
      side_since_price: '24180.55',
      candle_time: candle,
      script_version: 'dev',
      secret,
    }),
    signal: AbortSignal.timeout(5_000),
  })
  return { status: response.status, reply: await response.json() }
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
    /** Types into the element `css` finds, as a person would; on a button, ENTER presses it from the keyboard. */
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
/**
 * Opens the page with this Ctrl number (Ctrl 1 Dashboard, Ctrl 2 Market Data, Ctrl 3 Instruments, Ctrl 4 Client
 * accounts, Ctrl 5 Interactive API, Ctrl 6 Strategies, Ctrl 7 TradingView alerts), once the app shell is up, so that a
 * test run on its own does not press the keys before the app listens for them.
 */
async function openPage(digit) {
  await waitFor('the app shell', () => browser.script("return !!document.querySelector('[data-region=topbar]')"))
  await browser.script(`window.dispatchEvent(new KeyboardEvent('keydown', { key: '${digit}', code: 'Digit${digit}', ctrlKey: true, bubbles: true }))`)
}
/** Presses the enabled button with exactly this label; false when there is none. */
const pressButton = (label) =>
  browser.script("const b = [...document.querySelectorAll('button')].find((e) => e.innerText.trim() === arguments[0] && !e.disabled); b?.click(); return !!b", [label])
/** Presses the open dialog's enabled button with exactly this label; false when there is none. */
const pressDialogButton = (label) =>
  browser.script(
    "const b = [...document.querySelectorAll('[role=dialog] button')].find((e) => e.innerText.trim() === arguments[0] && !e.disabled); b?.click(); return !!b",
    [label],
  )
/** The texts of the body rows of the table with this accessible name. */
const rowsOf = (table) =>
  browser.script("return [...document.querySelectorAll('table')].filter((t) => t.getAttribute('aria-label') === arguments[0]).flatMap((t) => [...t.querySelectorAll('tbody tr')]).map((r) => r.innerText)", [table])
/** Sets a text field's value as typing would (an input event React hears), replacing what it held. */
const setField = (css, value) =>
  browser.script(
    "const el = document.querySelector(arguments[0]); if (!el) return false; Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(el, arguments[1]); el.dispatchEvent(new Event('input', { bubbles: true })); return true",
    [css, value],
  )
/** Clicks the open menu's item with exactly this label; false when there is none. */
const pressMenuItem = (label) =>
  browser.script("const m = [...document.querySelectorAll('[role=menuitem]')].find((e) => e.innerText.trim() === arguments[0]); m?.click(); return !!m", [label])

let driver
let browser
let database
let dataDir
let receiverPort
let fakeXts
let fakeXtsPort
let fakeAcme
let alertPort

before(async () => {
  assert.ok(existsSync(APP), `no app at ${APP}: run "just e2e", which builds it first`)
  const secret = process.env.APP_DEMO_SECRET
  assert.ok(secret && process.env.APP_DB_PASSWORD, 'APP_DEMO_SECRET and APP_DB_PASSWORD come from .env: run "just setup", then "just e2e"')

  assert.ok(existsSync(FAKE_XTS), `no pretend XTS at ${FAKE_XTS}: run "just e2e", which builds it first`)
  fakeXtsPort = await freePort()
  fakeXts = spawn(FAKE_XTS, ['--port', String(fakeXtsPort), '--auto-login'], { stdio: ['ignore', 'ignore', 'inherit'] })
  assert.ok(existsSync(FAKE_ACME), `no pretend certificate authority at ${FAKE_ACME}: run "just e2e", which builds it first`)
  const fakeAcmePort = await freePort()
  alertPort = await freePort()
  fakeAcme = spawn(FAKE_ACME, ['--port', String(fakeAcmePort), '--check-port', String(alertPort)], { stdio: ['ignore', 'ignore', 'inherit'] })
  database = devtool('test-db', 'create')
  receiverPort = await freePort()
  dataDir = mkdtempSync(join(tmpdir(), 'app-e2e-'))
  const example = readFileSync(join(ROOT, 'config', 'settings.example.toml'), 'utf8')
  // the keys of the pretend XTS (Market Data and client accounts) stay in memory: the test never writes to this
  // computer's key store
  // and so do the Let's Encrypt account key and the certificate's key, which come from the pretend certificate authority
  const directory = `http://127.0.0.1:${fakeAcmePort}/directory`
  const settings = example
    .replace('name = "trading"', `name = "${database}"`)
    .replace('port = 8442', `port = ${receiverPort}`)
    .replaceAll('key_store = "system"', 'key_store = "memory"')
    .replace('acme_directory = "https://acme-v02.api.letsencrypt.org/directory"', `acme_directory = "${directory}"`)
  assert.ok(settings.includes(database) && settings.includes(String(receiverPort)) && settings.includes('key_store = "memory"') && settings.includes(directory))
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
  fakeAcme?.kill()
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
  assert.ok(lights.includes(`TradingView: listening on this PC only (127.0.0.1:${receiverPort}); last alert none`), lights.join(' | '))

  const sentAt = Date.now()
  const { status, reply } = await sendMessage()
  assert.equal(status, 200)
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
    // The option window says how far its strikes are, then shows them (brief ALG-15)
    const pickedAt = Date.now()
    await openPage(2)
    let waiting = 'all in the first request'
    await waitFor('every strike of NIFTY streaming', async () => {
      const page = await browser.script(pageText)
      waiting = /NIFTY: strikes subscribing[^\n]*/.exec(page)?.[0] ?? waiting
      return /Streaming \d+ to \d+: \d+ strikes, \d+ options/.test(page)
    }, STRIKES_WITHIN_MS)
    t.diagnostic(`today’s list in use: NIFTY picked, every strike streams after ${Math.round((Date.now() - pickedAt) / 1000)} s (before: ${waiting})`)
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


/** The text of the accounts table's row of this account, or null. */
const accountRow = (name) =>
  browser.script("return [...document.querySelectorAll('tbody tr')].map((r) => r.innerText).find((t) => t.startsWith(arguments[0])) ?? null", [name])

/** The way to log in picked in the open dialog's "Log in with" (brief ALG-13 W1), or null. */
const loginMethodPicked = () => browser.script("return document.querySelector('[role=dialog] input[type=radio]:checked')?.value ?? null")
/** The open dialog's "Log in by itself" (brief ALG-25 J11): 'true', 'false', or null when the dialog has no switch. */
const logsInByItself = () => browser.script(`return document.querySelector('[role=dialog] [role=switch][aria-label="Log in by itself"]')?.getAttribute('aria-checked') ?? null`)
/** Turns "Log in by itself" on or off as a click would, and waits until the switch shows it. */
const pressLogInByItself = async (shows) => {
  assert.ok(await browser.script(`const s = document.querySelector('[role=dialog] [role=switch][aria-label="Log in by itself"]'); s?.click(); return !!s`), 'the dialog has the switch')
  await waitFor(`“Log in by itself” ${shows}`, async () => (await logsInByItself()) === shows)
}

test('Client accounts: CLIENT-04 added against the pretend XTS logs in with the key and secret, logs out and logs in again, then on the broker’s page through the login window; the keys never shown', async (t) => {
  await openPage(4)
  await waitFor('the empty Client accounts page', async () => (await browser.script(pageText)).includes('No client account yet'))
  assert.ok(await pressButton('Add account'), 'the empty page offers Add account')
  await waitFor('the Add dialog', async () => (await browser.script(dialogText)).includes('Add a client account'))
  // "Log in with" starts on the key and secret, which needs no return URL (brief ALG-13 W2, W5)
  assert.equal(await loginMethodPicked(), 'key_and_secret', 'a new account starts on Key and secret')
  assert.ok(await browser.script("return !document.querySelector('#account-return-url')"), 'no Return URL with the key and secret')
  // "Log in by itself" starts on (brief ALG-25 J11, PICK 156)
  assert.equal(await logsInByItself(), 'true', 'a new account logs in by itself')
  await pressLogInByItself('false')
  await pressLogInByItself('true')
  await browser.type('#account-name', 'CLIENT-04')
  await browser.type('#account-server', `http://127.0.0.1:${fakeXtsPort}`)
  const version = await browser.script("return document.querySelector('#account-api-version').value")
  assert.equal(version, 'interactive_1.0.1', 'the API version starts as the XTS document’s request example (brief ALG-12 V3)')
  await browser.type('#account-key', FAKE_INTERACTIVE_KEY)
  await browser.type('#account-secret', FAKE_INTERACTIVE_SECRET)
  assert.ok(await pressButton('Log in'), 'the Add dialog has its Log in button')

  // no login window: the app asks the pretend broker for the session with the key and secret and finishes (W4)
  let last = ''
  const done = await waitFor('the finished login', async () => {
    last = await browser.script(dialogText)
    return last.includes('CLIENT-04 is logged in') ? last : null
  }).catch((error) => {
    t.diagnostic(`the dialog said: ${last}`)
    throw error
  })
  assert.match(done, /Client code\s+PRETEND01\s+\(investor key\)/)
  assert.match(done, /Segments\s+NSE F&O, BSE F&O, NSE cash, BSE cash/)
  assert.match(done, /Key and secret\s+kept in memory only/)
  assert.ok(await pressButton('Done'), 'the finished login has Done')

  const row = await waitFor('CLIENT-04 logged in', async () => {
    const text = await accountRow('CLIENT-04')
    return text && /Logged in/.test(text) ? text : null
  })
  assert.match(row, /XTS\s+PRETEND01\s+Investor/)
  const broker = (await browser.script(lightLabels)).find((label) => label.startsWith('Broker:'))
  assert.match(String(broker), /^Broker: CLIENT-04 logged in today at \d\d:\d\d:\d\d IST$/)
  assert.ok(await browser.script("return !!document.querySelector('[aria-label=\"Client account: CLIENT-04\"]')"), 'the header picks CLIENT-04')
  const page = await browser.script(pageText)
  assert.doesNotMatch(page, new RegExp(`${FAKE_INTERACTIVE_KEY}|${FAKE_INTERACTIVE_SECRET}|pretend-access|pretend-session`), 'no key, secret or token is shown')
  assert.match(page, /Account history[\s\S]*Logged in[\s\S]*Account added[\s\S]*API version interactive_1\.0\.1; log in with key and secret/)

  // Log out from the row's menu, which asks first (part 6b), then Log in again with the saved keys. The menu opens from
  // the keyboard: a WebDriver element click reaches no pointer event on this button in WebKitGTK, while key presses do.
  await browser.type('[aria-label^="More for CLIENT-04"]', ENTER)
  await waitFor('the account menu', async () => (await browser.script(pageText)).includes('Log in again'))
  assert.ok(await pressMenuItem('Log out'), 'the menu has Log out')
  await waitFor('the Log out question', async () => (await browser.script(dialogText)).includes('Log out of CLIENT-04?'))
  assert.ok(await pressDialogButton('Log out'), 'the question has its Log out button')
  await waitFor('CLIENT-04 logged out', async () => {
    const text = await accountRow('CLIENT-04')
    return text && !/Logged in/.test(text)
  })
  const again = await waitFor('the Log in button', async () => ((await pressButton('Log in')) ? true : null))
  assert.ok(again)
  await waitFor('the second finished login', async () => (await browser.script(dialogText)).includes('CLIENT-04 is logged in'))
  assert.ok(await pressButton('Done'), 'the second finished login has Done')
  await waitFor('CLIENT-04 logged in again', async () => /Logged in/.test((await accountRow('CLIENT-04')) ?? ''))

  // Edit: "Log in by itself" turned off is saved on its own and needs no new login (brief ALG-25 J11)
  await browser.type('[aria-label^="More for CLIENT-04"]', ENTER)
  await waitFor('the account menu', async () => (await browser.script(pageText)).includes('Log in again'))
  assert.ok(await pressMenuItem('Edit'), 'the menu has Edit')
  await waitFor('the Edit dialog', async () => (await browser.script(dialogText)).includes('Edit CLIENT-04'))
  assert.equal(await logsInByItself(), 'true', 'Edit shows the account’s switch')
  await pressLogInByItself('false')
  assert.ok(await pressDialogButton('Save'), 'Edit has Save')
  await waitFor('the Edit dialog closed', async () => (await browser.script(dialogText)) === '')
  await waitFor('the switch in the account history', async () => (await browser.script(pageText)).includes('log in by itself: on to off'))
  assert.match(await accountRow('CLIENT-04'), /Logged in/, 'today’s session stays')

  // Edit: the broker's login page is saved at once (W7), with the Return URL and the note on its answer (W9); Log in
  // again then opens the login window on the pretend broker page, which logs in by itself
  await browser.type('[aria-label^="More for CLIENT-04"]', ENTER)
  await waitFor('the account menu', async () => (await browser.script(pageText)).includes('Log in again'))
  assert.ok(await pressMenuItem('Edit'), 'the menu has Edit')
  await waitFor('the Edit dialog', async () => (await browser.script(dialogText)).includes('Edit CLIENT-04'))
  assert.equal(await loginMethodPicked(), 'key_and_secret', 'Edit shows the account’s way to log in')
  assert.ok(await browser.script("const r = document.querySelector('label[for=\"login-method-broker_page\"] [role=radio]'); r?.click(); return !!r"), 'Log in with has the broker’s page')
  const edit = await waitFor('the Return URL and its note', async () => {
    const text = await browser.script(dialogText)
    return text.includes('Return URL') && text.includes('cannot read this page’s answer yet (K-57)') ? text : null
  })
  assert.equal(await loginMethodPicked(), 'broker_page', edit)
  assert.equal(await logsInByItself(), null, 'no switch with the broker’s page')
  assert.ok(await pressDialogButton('Save'), 'Edit has Save')
  await waitFor('the Edit dialog closed', async () => (await browser.script(dialogText)) === '')
  await waitFor('the change in the account history', async () => (await browser.script(pageText)).includes('log in with key and secret → the broker’s page'))
  await browser.type('[aria-label^="More for CLIENT-04"]', ENTER)
  await waitFor('the account menu', async () => (await browser.script(pageText)).includes('Log in again'))
  assert.ok(await pressMenuItem('Log in again'), 'the menu has Log in again')
  await waitFor('the login through the login window', async () => (await browser.script(dialogText)).includes('CLIENT-04 is logged in'))
  assert.ok(await pressButton('Done'), 'the login on the broker’s page has Done')
  await waitFor('CLIENT-04 logged in on the broker’s page', async () => /Logged in/.test((await accountRow('CLIENT-04')) ?? ''))
  t.diagnostic(`row: ${(await accountRow('CLIENT-04')).replace(/\s+/g, ' ')}`)
})

test('Interactive API: CLIENT-04’s margin, the broker’s order book and positions, the Dashboard signal, and Log out asks first', async (t) => {
  await openPage(5)
  let last = ''
  const text = await waitFor('the margin, the order book and the positions of CLIENT-04', async () => {
    last = await browser.script(pageText)
    return last.includes('Available margin') && last.includes(FAKE_MARGIN) && /Total/.test(last) && last.includes(`Not from ${PRODUCT}`) ? last : null
  }).catch((error) => {
    t.diagnostic(`the page said: ${last}`)
    throw error
  })
  assert.match(text, /Interactive API/)
  assert.match(text, /Read-only: orders come only from strategy runs/)
  assert.match(text, /Position match\s+Paper runs are matched with the paper ledger/)
  assert.doesNotMatch(text, new RegExp(`${FAKE_INTERACTIVE_KEY}|${FAKE_INTERACTIVE_SECRET}|pretend-access|pretend-session`), 'no key, secret or token is shown')

  // the pretend broker's sample book: three orders and two positions, none placed by the app
  const orders = await rowsOf('Broker order book')
  assert.equal(orders.length, 3, orders.join(' | '))
  assert.ok(orders.every((row) => row.includes(`Not from ${PRODUCT}`)), orders.join(' | '))
  const positions = await rowsOf('Broker positions')
  assert.ok(positions.length >= 2, positions.join(' | '))
  t.diagnostic(`orders: ${orders.length}, position rows: ${positions.length}`)

  // Check margin reads it now; the button waits for the answer
  assert.ok(await pressButton('Check margin'), 'the page has Check margin')
  await waitFor('Check margin done', async () => (await browser.script("return [...document.querySelectorAll('button')].some((e) => e.innerText.trim() === 'Check margin' && !e.disabled)")) || null)
  assert.ok((await browser.script(pageText)).includes(FAKE_MARGIN))

  // Log out asks first; Cancel keeps the session
  await browser.type('[aria-label^="More for CLIENT-04"]', ENTER)
  await waitFor('the page’s menu', async () => (await browser.script("return document.querySelectorAll('[role=menuitem]').length")) > 0)
  assert.ok(await pressMenuItem('Log out'), 'the menu has Log out')
  const question = await waitFor('the Log out question', async () => {
    const dialog = await browser.script(dialogText)
    return dialog.includes('Log out of CLIENT-04?') ? dialog : null
  })
  assert.match(question, /needs your password and TOTP/)
  assert.match(question, /trading terminal stays as it is/)
  assert.ok(await pressDialogButton('Cancel'), 'the question has Cancel')
  await waitFor('the question closed', async () => (await browser.script(dialogText)) === '')
  const broker = (await browser.script(lightLabels)).find((label) => label.startsWith('Broker:'))
  assert.match(String(broker), /^Broker: CLIENT-04 logged in today at \d\d:\d\d:\d\d IST$/)

  await openPage(1)
  const signals = await waitFor('the Interactive API signal', async () => {
    const health = await browser.script("return document.querySelector('[role=group][aria-label=Health]')?.innerText ?? ''")
    return /Interactive API\s+(Logged in · 1 account|No trading today)/.test(health) ? health : null
  })
  t.diagnostic(signals.replace(/\s+/g, ' '))
})

test('Strategies: ADC TF added from its preset with a NIFTY alert, messages checked on its rows, DEMO marked, and the Dashboard says This PC only', async (t) => {
  await openPage(6)
  // the DEMO strategy of this development build, with the message of the first test on its NIFTY row
  const demo = await waitFor('DEMO and its NIFTY row', async () => {
    const rows = await rowsOf('Alerts mapped to DEMO')
    return rows.find((row) => row.startsWith('NIFTY') && /from this PC/.test(row)) ?? null
  })
  assert.match(demo, /Long\s+\d\d:\d\d candle, at\s+\d\d:\d\d:\d\d/)
  assert.match(await browser.script(pageText), /DEMO\s+Development only/)

  // Add strategy starts from the ADC TF preset: every field filled from the plan
  assert.ok(await pressButton('Add strategy'), 'the page has Add strategy')
  await waitFor('the Add dialog', async () => (await browser.script(dialogText)).includes('Add a strategy'))
  const values = await browser.script(
    "return ['strategy-name', 'strategy-candle', 'strategy-alert-after', 'strategy-square-off-after'].map((id) => document.getElementById(id)?.value)",
  )
  assert.deepEqual(values, ['ADC TF', '1', '1 min 30 s', '5 min'])
  assert.match(await browser.script(dialogText), /keeps it in memory only/)
  assert.ok(await pressDialogButton('Save strategy'), 'the Add dialog has Save strategy')
  const savedAt = Date.now()
  await waitFor('ADC TF added and picked', async () => /ADC TF\s+Active/.test(await browser.script(pageText)))
  t.diagnostic(`ADC TF shown ${Date.now() - savedAt} ms after Save strategy`)
  const page = await browser.script(pageText)
  assert.match(page, /Secret code\s+•+\s+Copy/)
  // Copy puts the code on the clipboard from the engine's side: the page never holds it (rule A10)
  assert.ok(await browser.script("const b = document.querySelector('[aria-label=\"Copy the secret code\"]'); b?.click(); return !!b"), 'the steps have Copy for the secret code')
  await waitFor('the secret code copied', async () => (await browser.script(pageText)).includes('Secret code copied'))
  assert.match(page, /History[\s\S]*Secret code made[\s\S]*Strategy added\s+from the ADC TF preset: 1-minute candles; Long, Short, Flat; 1 min 30 s and 5 min/)

  // Add alert: NIFTY from the instrument list (Market Data was set up by an earlier test)
  assert.ok(await pressButton('Add alert'), 'the new strategy offers Add alert')
  const options = await waitFor('the instrument list in Add alert', async () => {
    const text = await browser.script(dialogText)
    return /NIFTY|No instrument list yet/.test(text) ? text : null
  })
  if (/No instrument list yet/.test(options)) {
    t.diagnostic('no instrument list today: the alert row is checked on a trading day after 08:30 IST')
    assert.ok(await pressDialogButton('Cancel'))
  } else {
    await browser.type('[role=dialog] [cmdk-input]', 'NIFTY')
    await waitFor('NIFTY chosen', async () => (await browser.script("return document.getElementById('alert-name-in-messages')?.value")) === 'NIFTY')
    assert.ok(await pressDialogButton('Add alert'), 'the dialog has Add alert')
    await waitFor('the NIFTY row', async () => (await rowsOf('Alerts mapped to ADC TF')).some((row) => /^NIFTY[\s\S]*No message yet/.test(row)))

    // a message with a wrong secret code is rejected and counted on the row as not followed
    const wrongAt = Date.now()
    const wrong = await sendMessage({ strategy: 'ADC TF', secret: 'not-the-code-'.padEnd(40, 'x') })
    assert.deepEqual([wrong.status, wrong.reply.code], [401, 'signals.not_authorised'])
    const row = await waitFor('the rejected message on the NIFTY row', async () => {
      const rows = await rowsOf('Alerts mapped to ADC TF')
      return rows.find((r) => /0 accepted · 1 not followed/.test(r)) ?? null
    })
    t.diagnostic(`ADC TF NIFTY, ${Date.now() - wrongAt} ms after sending: ${row.replace(/\s+/g, ' ')}`)
  }

  // DEMO's message for BANKNIFTY, which has no alert row: rejected as not mapped, listed under DEMO's rows
  const unmappedAt = Date.now()
  const unmapped = await sendMessage({ instrument: 'BANKNIFTY' })
  assert.deepEqual([unmapped.status, unmapped.reply.code], [422, 'signals.not_mapped'])
  await browser.script("[...document.querySelectorAll('nav[aria-label=Strategies] button')].find((b) => b.innerText.startsWith('DEMO'))?.click()")
  const notMapped = await waitFor('BANKNIFTY not mapped under DEMO', async () => {
    const rows = await rowsOf('Alerts mapped to DEMO')
    return rows.find((r) => r.startsWith('BANKNIFTY') && /not mapped/.test(r)) ?? null
  })
  assert.match(notMapped, /1 rejected · last \d\d:\d\d:\d\d/)
  t.diagnostic(`DEMO BANKNIFTY not mapped, shown ${Date.now() - unmappedAt} ms after sending`)

  // the header light and the Dashboard signal: no alert address yet, so this PC only (brief H1)
  const tradingView = (await browser.script(lightLabels)).find((label) => label.startsWith('TradingView:'))
  assert.match(String(tradingView), new RegExp(`^TradingView: listening on this PC only \\(127\\.0\\.0\\.1:${receiverPort}\\); last alert \\d\\d:\\d\\d:\\d\\d IST$`))
  await openPage(1)
  const signals = await waitFor('the Alert receiver signal', async () => {
    const health = await browser.script("return document.querySelector('[role=group][aria-label=Health]')?.innerText ?? ''")
    return /Alert receiver\s+This PC only/.test(health) ? health : null
  })
  t.diagnostic(signals.replace(/\s+/g, ' '))
})

test('TradingView alerts: the alert address saved, its certificate from the pretend certificate authority, the light and signal, and the Received tab', async (t) => {
  await openPage(7)
  // before an address is saved: alerts come from this PC only, and the steps ask for the domain and the port
  await waitFor('the Setup tab before an address', async () => /Not set up\s+Until it is, alerts reach/.test(await browser.script(pageText)))
  const steps = () => browser.script("return document.querySelector('[aria-label=\"Set-up steps\"]')?.innerText ?? ''")
  assert.match(await steps(), /Alert domain/)
  await browser.type('input[aria-label="Alert domain"]', ALERT_DOMAIN)
  assert.ok(await setField('input[aria-label="Port on this PC"]', String(alertPort)), 'step 2 has the port field')
  assert.ok(await pressButton('Save'), 'the steps have Save')
  await waitFor('the address saved and listening', async () => {
    const page = await browser.script(pageText)
    return page.includes(`https://${ALERT_DOMAIN}/hooks/tradingview`) && /Waiting for the certificate/.test(page) && new RegExp(`Port on this PC\\s+${alertPort}\\s+·\\s+listening since`).test(page)
  })
  assert.match(await browser.script(pageText), /Alert address saved/)

  // step 5: Get certificate waits for the Subscriber Agreement, then the pretend certificate authority checks this PC
  assert.equal(await pressButton('Get certificate'), false, 'Get certificate waits for the agreement')
  assert.ok(await browser.script("const c = document.querySelector('[aria-label=\"Set-up steps\"] [role=checkbox]'); c?.click(); return !!c"), 'step 5 has the agreement box')
  await waitFor('Get certificate enabled', () => pressButton('Get certificate'))
  const askedAt = Date.now()
  const working = await waitFor('the certificate got', async () => {
    const page = await browser.script(pageText)
    return /Ready\s+No message yet/.test(page) ? page : null
  })
  t.diagnostic(`certificate got ${Date.now() - askedAt} ms after Get certificate`)
  assert.match(working, /Valid\s+\w{3} \d{1,2} \w{3} \d{4} \d\d:\d\d to \w{3} \d{1,2} \w{3} \d{4} \d\d:\d\d IST/)
  assert.match(working, /Private key\s+in memory only \(development setting\)/)
  assert.doesNotMatch(working, /BEGIN|PRIVATE KEY-/)
  // the allowed senders start as TradingView's four
  const senders = await rowsOf('Allowed senders')
  assert.deepEqual(senders.map((row) => row.split(/\s+/)[0]), ['52.89.214.238', '34.212.75.30', '54.218.53.128', '52.32.178.7'])

  // the header light and the Dashboard signal follow the address (brief H1)
  // in market hours the ADC TF NIFTY row of the Strategies test has had no accepted message, so the light says so first
  const arriving = new RegExp(`^TradingView: (alerts arrive at ${ALERT_DOMAIN.replaceAll('.', '\\.')}|ADC TF NIFTY has sent no message since the open)`)
  const tradingView = await waitFor('the TradingView light', async () => (await browser.script(lightLabels)).find((label) => arriving.test(label)))
  t.diagnostic(tradingView)

  // the Received tab: the earlier tests' messages from this PC, newest first, each with its result
  await browser.script("[...document.querySelectorAll('[role=tab]')].find((b) => b.innerText.startsWith('Received'))?.click()")
  const received = await waitFor('the received messages', async () => {
    const rows = await rowsOf('Alerts received today')
    return rows.some((row) => /DEMO\s+NIFTY/.test(row)) ? rows : null
  })
  t.diagnostic(`${received.length} messages on the Received tab`)
  assert.ok(received.some((row) => /DEMO\s+BANKNIFTY[\s\S]*Rejected/.test(row)), 'the message for BANKNIFTY is listed as rejected')
  // one message in full: the body as received, the secret code removed
  assert.ok(await browser.script("const b = document.querySelector('[aria-label^=\"Details of the alert received at\"]'); b?.click(); return !!b"), 'each row has Details')
  const detail = await waitFor('the details sheet', async () => {
    const text = await browser.script(dialogText)
    return /Message as received, secret code removed\s+\{/.test(text) ? text : null
  })
  // the body as stored, the secret code's value replaced (rule C5)
  assert.match(detail, /"secret": "\[redacted\]"/)
  assert.ok(!detail.includes(process.env.APP_DEMO_SECRET), 'the secret code never shows')
  await browser.script("document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }))")

  await openPage(1)
  const signal = await waitFor('the Alert receiver signal', async () => {
    const health = await browser.script("return document.querySelector('[role=group][aria-label=Health]')?.innerText ?? ''")
    return /Alert receiver\s+(Ready|Late · ADC TF NIFTY)/.test(health) ? health : null
  })
  t.diagnostic(signal.replace(/\s+/g, ' '))
})

/**
 * Opens a page from the page list by its label (Paper trading has no Ctrl number). The rail shows only the groups, so
 * there the group's button opens its pages first, from the keyboard (as Log out's menu above).
 */
async function openPageNamed(label, group) {
  await waitFor('the app shell', () => browser.script("return !!document.querySelector('[data-region=topbar]')"))
  const press = "const b = [...document.querySelectorAll('[data-sidebar=menu-button]')].find((e) => e.innerText.trim() === arguments[0] && e.getAttribute('aria-disabled') !== 'true'); b?.click(); return !!b"
  if (await browser.script(press, [label])) return
  await browser.type(`[data-region=sidebar] [aria-label="${group}"]`, ENTER)
  await waitFor(`${label} among the ${group} pages`, () => browser.script(press, [label]))
}
/** Picks the option whose text starts with `text` in the list `css` finds, as a person would; false when there is none. */
const pickOption = (css, text) =>
  browser.script(
    "const s = document.querySelector(arguments[0]); const o = s && [...s.options].find((e) => e.text.trim().startsWith(arguments[1])); if (!o) return false; s.value = o.value; s.dispatchEvent(new Event('change', { bubbles: true })); return true",
    [css, text],
  )
/** The text of the chain card of this decision ("D-5092") on Logs and alerts' Event log; empty while it is not shown. */
const chainText = "return document.querySelector('[aria-label=\"Chain of ' + arguments[0] + '\"]')?.innerText ?? ''"
/** Opens the tab with this label on the page shown. */
const openTab = (label) => browser.script("const t = [...document.querySelectorAll('[role=tab]')].find((e) => e.innerText.trim().startsWith(arguments[0])); t?.click(); return !!t", [label])
/** The paper journey's run: its label, and whether it traded (in market hours); null when no run was started. */
let paperRun = null
/** Whether the app's clock (this process's too) is in market hours on a weekday, with a few minutes to spare: 09:15 to 15:25 IST. */
function inMarketHours() {
  const ist = new Date(Date.now() + 330 * 60_000)
  const minutes = ist.getUTCHours() * 60 + ist.getUTCMinutes()
  return ist.getUTCDay() >= 1 && ist.getUTCDay() <= 5 && minutes >= 9 * 60 + 15 && minutes <= 15 * 60 + 25
}

test('Strategy runs on paper: paper money set, a DEMO run on NIFTY holds both legs after a Long message, then Stop new orders and Square off everything', async (t) => {
  // Paper trading: CLIENT-04 has no paper money yet, and Set paper money asks for it (rule E9)
  await openPageNamed('Paper trading', 'Testing')
  await waitFor('no paper money yet', async () => (await browser.script(pageText)).includes('No paper money yet for CLIENT-04'))
  assert.ok(await pressButton('Set paper money'), 'the empty ledger offers Set paper money')
  await waitFor('the paper money question', async () => (await browser.script(dialogText)).includes('Set paper money for CLIENT-04'))
  await browser.type('#paper-money', '50,00,000')
  assert.ok(await pressDialogButton('Set paper money'), 'the question has Set paper money')
  const ledger = await waitFor('the paper ledger', async () => {
    const text = await browser.script(pageText)
    return /Paper money\s+₹50,00,000\.00/.test(text) ? text : null
  })
  assert.match(ledger, /Available\s+₹50,00,000\.00/)
  assert.match(ledger, /No fills yet/)

  // New strategy run: DEMO on NIFTY for CLIENT-04, 1 lot, on paper (rules A1-A11, PICK 38)
  await openPage(9)
  await waitFor('the New strategy run form', async () => (await browser.script(pageText)).includes('In the plan’s order, with its defaults'))
  if (!(await waitFor('the instrument choices', () => browser.script("return document.getElementById('run-instrument')?.options.length ?? 0")).then(() => pickOption('#run-instrument', 'NIFTY')))) {
    t.diagnostic('NIFTY is not picked (no instrument list today): a run is started on a trading day after 08:30 IST')
    return
  }
  assert.ok(await waitFor('DEMO for NIFTY', () => pickOption('#run-strategy', 'DEMO')), 'DEMO has an alert row for NIFTY')
  assert.ok(await setField('#run-lots', '1'), 'the form has Quantity')
  await waitFor('Start run… enabled', () => pressButton('Start run…'))
  const question = await waitFor('the Start question', async () => {
    const text = await browser.script(dialogText)
    return /^Start .+\?/.test(text) ? text : null
  })
  const label = /^Start (.+)\?/.exec(question)[1]
  assert.match(question, /DEMO/)
  assert.ok(await pressDialogButton('Start run'), 'the question has Start run')
  // Running strategies opens with the new run picked: following, holding nothing yet
  await waitFor(`${label} on Running strategies`, async () => {
    const text = await browser.script(pageText)
    return text.includes(label) && text.includes('Stop & square off') && /Position\s+Both legs and the hedge, from the paper ledger\s+Holds nothing/.test(text)
  })
  t.diagnostic(`started ${label}`)

  const traded = inMarketHours()
  if (!traded) {
    t.diagnostic('outside market hours: the Long message and the fills are checked when the test runs from 09:15 to 15:25 IST on a trading day')
  } else {
    // A Long message for DEMO NIFTY: the run buys the call at the ask, then sells the put at the bid (rules B, C). The
    // first test's message may be for the same candle, which would be a duplicate, so it waits for the next one.
    const earlier = sentCandles.get('DEMO:NIFTY') ?? ''
    await waitFor('a candle newer than the first test’s', () => lastClosedMinuteIst() > earlier, 70_000)
    const sentAt = Date.now()
    const { status, reply } = await sendMessage()
    assert.deepEqual([status, reply.result], [200, 'accepted'], JSON.stringify(reply))
    let last = ''
    const held = await waitFor('Long with both legs filled', async () => {
      last = await browser.script(pageText)
      return /Call leg\s+NIFTY [^\n]*CE\s+Bought/.test(last) && /Put leg\s+NIFTY [^\n]*PE\s+Sold/.test(last) ? last : null
    }).catch((error) => {
      t.diagnostic(`the page said: ${last}`)
      throw error
    })
    t.diagnostic(`both legs held ${Date.now() - sentAt} ms after the message (D-${reply.decision_id})`)
    assert.match(held, /Holds\s+Long in /)

    // Positions (part 8b, rules B1-B3): the run's group with both legs from the paper ledger, then the account's open P&L
    await openPageNamed('Positions', 'Trading')
    const legs = await waitFor('both legs on Positions', async () => {
      const rows = await rowsOf('Open legs and hedges')
      return rows.some((row) => /^Call leg\s+NIFTY [^\n]*CE\s+Bought/.test(row)) && rows.some((row) => /^Put leg\s+NIFTY [^\n]*PE\s+Sold/.test(row)) ? rows : null
    })
    assert.ok(legs.some((row) => row.includes(label)), `the group is named ${label}`)
    assert.ok(legs.some((row) => row.startsWith('Open P&L on CLIENT-04')), 'the account’s open P&L closes the table')
  }
  paperRun = { label, traded }

  // Stop new orders from the header (rule F5): it asks first, then shows solid red
  assert.ok(await pressButton('Stop new orders'), 'the header has Stop new orders')
  await waitFor('the Stop new orders question', async () => (await browser.script(dialogText)).includes('Stop new orders on every run?'))
  assert.ok(await pressDialogButton('Stop new orders'), 'the question has Stop new orders')
  await waitFor('New orders stopped in the header', async () => (await browser.script(headerText)).includes('New orders stopped'))

  // Square off everything from the Dashboard's banner (rule F6): every run stops once squared off
  await openPage(1)
  await waitFor('the banner’s Square off everything…', () => pressButton('Square off everything…'))
  await waitFor('the Square off everything question', async () => (await browser.script(dialogText)).includes('Square off everything and stop every run?'))
  assert.ok(await pressDialogButton('Square off everything'), 'the question has Square off everything')
  await openPage(8)
  // beside its name, when it stopped and why (approved preview): "Stopped 10:01:12 · by you"
  let page = ''
  const stopped = await waitFor(`${label} stopped, holding nothing`, async () => {
    page = await browser.script(pageText)
    return /Stopped \d\d:\d\d:\d\d · by you/.test(page) && /Holds nothing\. Its records stay here/.test(page) ? page : null
  }).catch((error) => {
    t.diagnostic(`the page said: ${page}`)
    throw error
  })
  assert.match(stopped, /Start a copy/)

  // Paper trading: the four fills (the call bought, the put sold, then both squared off), each with its decision
  await openPageNamed('Paper trading', 'Testing')
  if (!traded) {
    await waitFor('no fills', async () => (await browser.script(pageText)).includes('No fills yet'))
    return
  }
  const fills = await waitFor('the four simulated fills', async () => {
    const rows = await rowsOf('Simulated fills')
    return rows.length === 4 ? rows : null
  })
  t.diagnostic(fills.map((row) => row.replace(/\s+/g, ' ')).join(' | '))
  assert.ok(fills.every((row) => /D-\d+/.test(row)), 'every fill names its decision')
})

test('Records: the paper run’s orders, fills and finished trade, and its exit decision opens its whole chain, then its orders', async (t) => {
  // Paper trading's All fills opens Trades (part 8b); once everything is squared off, Positions holds nothing
  await openPageNamed('Paper trading', 'Testing')
  await waitFor('All fills: Trades', () => pressButton('All fills: Trades'))
  await waitFor('the Trades page', async () => (await browser.script(pageText)).includes('Every fill on CLIENT-04’s paper ledger'))
  await openPageNamed('Positions', 'Trading')
  await waitFor('nothing open on Positions', async () => (await browser.script(pageText)).includes('Nothing is open on CLIENT-04’s paper ledger'))
  if (!paperRun?.traded) {
    await openPageNamed('Orders', 'Trading')
    await waitFor('no orders today', async () => (await browser.script(pageText)).includes('No orders today yet'))
    await openPageNamed('Trades', 'Trading')
    await waitFor('no fills today', async () => (await browser.script(pageText)).includes('No fills today yet'))
    await openPageNamed('Trade history', 'Records')
    await waitFor('no finished trade', async () => (await browser.script(pageText)).includes('No finished trade yet'))
    t.diagnostic('no paper orders today (no run traded): the records are checked when the test runs from 09:15 to 15:25 IST on a trading day')
    return
  }
  const { label } = paperRun

  // Orders: today's four paper orders (the entry's two, then the square off's two), each filled, with its decision and trade
  await openPageNamed('Orders', 'Trading')
  const orders = await waitFor('the four paper orders', async () => {
    const rows = await rowsOf('Orders')
    return rows.length === 4 ? rows : null
  })
  t.diagnostic(orders.map((row) => row.replace(/\s+/g, ' ')).join(' | '))
  assert.ok(orders.every((row) => row.includes(label) && /D-\d+ · trade 1/.test(row) && /Filled/.test(row)), 'every order is the run’s, filled, with its decision and trade')

  // Trades: the four fills, each matched to its decision and trade
  await openPageNamed('Trades', 'Trading')
  const fills = await waitFor('the four fills', async () => {
    const rows = await rowsOf('Trades')
    return rows.length === 4 ? rows : null
  })
  assert.ok(fills.every((row) => row.includes(label) && /D-\d+ · trade 1/.test(row)), 'every fill is the run’s, with its decision and trade')

  // Trade history: the finished Long trade, ended by the owner's square off, and the tie with the paper ledger (rules E1, E2, E5)
  await openPageNamed('Trade history', 'Records')
  // the table's last row is the tie of the finished trades with the paper ledger's booked P&L
  const trade = await waitFor('the finished trade', async () => {
    const rows = (await rowsOf('Finished trades')).filter((row) => row.includes(label))
    return rows.length === 1 ? rows[0] : null
  })
  t.diagnostic(trade.replace(/\s+/g, ' '))
  assert.ok(/trade 1/.test(trade) && /Long/.test(trade) && /Stop & square off/.test(trade), trade)
  const tie = (await rowsOf('Finished trades')).at(-1)
  assert.match(tie, /= the paper ledger’s booked P&L since/)
  // its steps: the entry and the exit, then the trade's total ("Trade 1")
  assert.ok(await pressButton('trade 1'), 'the trade opens its steps')
  const steps = await waitFor('the trade’s steps', async () => {
    const rows = await rowsOf('Finished trades')
    return rows.find((row) => /Trade 1/.test(row) && /Entry/.test(row) && /Exit/.test(row)) ?? null
  })
  t.diagnostic(steps.replace(/\s+/g, ' '))

  // the exit decision opens its whole chain in Logs and alerts (part 8c, rule C4); Orders of it lists only that
  // decision's two orders (the square off), on its day and run
  const exit = await browser.script(
    "const b = [...document.querySelectorAll('table[aria-label=\"Finished trades\"] tbody tr:first-child button')].find((e) => /^D-\\d+$/.test(e.innerText.trim())); b?.click(); return b?.innerText.trim() ?? null",
  )
  assert.ok(exit, 'the trade names its exit decision')
  const chain = await waitFor(`the chain of ${exit}`, async () => {
    const text = await browser.script(chainText, [exit])
    return text.includes('Your action: Square off everything') && text.includes('2 orders, all filled') ? text : null
  })
  t.diagnostic(chain.replace(/\s+/g, ' ').slice(0, 600))
  assert.ok(await pressButton(`Orders of ${exit}`), 'the chain has Orders of its decision')
  const picked = await waitFor(`the two orders of ${exit}`, async () => {
    const rows = await rowsOf('Orders')
    return rows.length === 2 && rows.every((row) => row.includes(exit)) ? rows : null
  })
  assert.equal(picked.length, 2)
  assert.ok(await pressButton('Show all orders'), 'the decision filter can be cleared')
  await waitFor('all four orders again', async () => (await rowsOf('Orders')).length === 4)
})

test('Logs and alerts: the bell and the Alerts tab, the paper run’s Square off everything with its whole chain and its App log lines, your audit entries, and Try an alert', async (t) => {
  // The bell (rule B2) counts the alerts this PC has not shown yet: DEMO's message for BANKNIFTY (Strategies) raised one
  await openPage(1)
  const BELL = '[data-region=topbar] button[aria-label^=Alerts]'
  const bellLabel = () => browser.script("return document.querySelector(arguments[0])?.getAttribute('aria-label') ?? null", [BELL])
  const bellList = "return document.querySelector('[aria-label=\"The newest alerts\"]')?.innerText ?? ''"
  const counted = await waitFor('the bell’s count', async () => {
    const label = await bellLabel()
    return label?.startsWith('Alerts:') ? label : null
  })
  t.diagnostic(counted)
  await browser.type(BELL, ENTER)
  const newest = await waitFor('DEMO’s rejected messages in the bell’s list', async () => {
    const text = await browser.script(bellList)
    return text.includes('DEMO: messages for BANKNIFTY are rejected') ? text : null
  })
  t.diagnostic(newest.replace(/\s+/g, ' ').slice(0, 300))
  // All alerts opens the Alerts tab, every alert kept as it was raised (rule B3); opening the list marked them seen
  assert.ok(await pressButton('All alerts'), 'the list has All alerts')
  await waitFor('the Alerts tab', async () => {
    const text = await browser.script(pageText)
    return text.includes('Kept as they were raised') && text.includes('DEMO: messages for BANKNIFTY are rejected')
  })
  await waitFor('the bell with nothing new', async () => (await bellLabel()) === 'Alerts')

  // The Event log (rules C1, C2): today's decisions; the paper run's last is your Square off everything, with its chain
  assert.ok(await openTab('Event log'), 'the page has the Event log')
  let decision = null
  if (!paperRun) {
    t.diagnostic('no paper run today: its decisions are checked on a trading day after 08:30 IST')
  } else {
    const { label, traded } = paperRun
    const item = await waitFor(`${label}’s Square off everything among the day’s decisions`, () =>
      browser.script(
        "const b = [...document.querySelectorAll('[aria-label=\"The day’s decisions\"] button')].find((e) => e.innerText.includes(arguments[0]) && e.innerText.includes('Square off everything')); b?.click(); return b?.innerText ?? null",
        [label],
      ),
    )
    decision = /D-\d+/.exec(item)[0]
    const chain = await waitFor(`the chain of ${decision}`, async () => {
      const text = await browser.script(chainText, [decision])
      return text.includes('Your action: Square off everything') && text.includes(`${label} held`) ? text : null
    })
    t.diagnostic(chain.replace(/\s+/g, ' ').slice(0, 600))
    if (traded) assert.match(chain, /2 orders, all filled/)

    // The App log (rule D1): today's file; a search for the decision number finds its lines
    assert.ok(await openTab('App log'), 'the page has the App log')
    await waitFor('the App log', async () => (await browser.script(pageText)).includes('newest first'))
    assert.ok(await setField('[aria-label="Search the lines"]', decision.slice(2)), 'the App log has its search')
    const lines = await waitFor(`the App log’s lines with ${decision}`, async () => {
      const text = await browser.script("return document.querySelector('[aria-label=\"App log lines\"]')?.innerText ?? ''")
      return text.includes(decision) ? text : null
    })
    t.diagnostic(lines.replace(/\s+/g, ' ').slice(0, 400))
  }

  // The Audit log (rule E1): your entries, kept as written; Set paper money among them, Square off everything once it ran
  assert.ok(await openTab('Audit log'), 'the page has the Audit log')
  await waitFor('the Audit log', async () => (await browser.script(pageText)).includes('Kept as written'))
  await waitFor('You among who wrote', () =>
    browser.script("const b = [...document.querySelectorAll('button[aria-pressed]')].find((e) => e.innerText.trim().startsWith('You')); b?.click(); return !!b"),
  )
  const yours = await waitFor('your audit entries', async () => {
    const text = await browser.script(pageText)
    return text.includes('paper.money_set') && (!decision || text.includes('everything.squared_off')) ? text : null
  })
  assert.doesNotMatch(yours, /alert\.received/)

  // Settings: Try an alert (rule F3, K-21) brings a test alert 5 seconds later, here and in the bell, marked Test
  await openPageNamed('Settings', 'Settings')
  await waitFor('Try an alert', () => pressButton('Try an alert'))
  const came = await waitFor('the test alert', async () => {
    const text = await browser.script(pageText)
    return /The test alert came at \d\d:\d\d:\d\d/.test(text) ? text : null
  })
  assert.match(came, /allow notifications for /)
  await waitFor('the bell counts the test alert', async () => (await bellLabel())?.startsWith('Alerts: 1 not seen'))
  await browser.type(BELL, ENTER)
  await waitFor('the test alert in the bell’s list', async () => /Test alert\s*Test/.test(await browser.script(bellList)))
  await browser.script("document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }))")
})
