// The Market Data page in the states of its approved previews (test plans of the briefs ALG-5 and ALG-15): set-up, no
// key store, connected with its cards, the price cards and the log, strikes still subscribing, each banner, the market
// closed, and the Check now results.
// Drawn from plain values with React's own server renderer, so no browser is needed.
import { renderToStaticMarkup } from 'react-dom/server'
import { describe, expect, it } from 'vitest'
import { EngineError } from '@/lib/engine/api'
import type { LogRow, MarketDataStatus, PricesView, Readiness, RequestsView } from '@/lib/engine/types'
import { checkReport, connected, expiryWindow, marketData, pick, pricesView, strikeRows } from '@/test/rows'
import { CheckBody } from './CheckDialog'
import { MarketDataView, type MarketDataActions } from './MarketDataPage'
import { SetUpForm } from './SetUpForm'

const ENTITY: Record<string, string> = { lt: '<', gt: '>', amp: '&', quot: '"', '#x27': "'" }

const actions: MarketDataActions = {
  setUp: async () => undefined,
  connect: () => undefined,
  reconnect: () => undefined,
  retryNow: () => undefined,
  disconnect: async () => undefined,
  check: async () => checkReport(),
  busy: false,
}

const LOG: LogRow[] = [
  { event_id: 3, at: '2026-12-14T03:00:07Z', event: 'instrument_list.downloaded', detail: '212 instruments, 84,213 contracts, 1 change', trace_id: 'c3' },
  { event_id: 2, at: '2026-12-14T02:55:04Z', event: 'market_data.stream_connected', detail: '', trace_id: 'b2' },
  { event_id: 1, at: '2026-12-14T02:55:03Z', event: 'market_data.logged_in', detail: 'session valid until Tue 15 Dec, 08:25 IST', trace_id: 'a1' },
]

const textOf = (html: string) =>
  html
    .replace(/<[^>]+>/g, ' ')
    .replace(/\s+/g, ' ')
    .replace(/&(lt|gt|amp|quot|#x27);/g, (_, name: string) => ENTITY[name]!)

function draw(md?: MarketDataStatus, log: LogRow[] | undefined = LOG, error: unknown = null, prices?: PricesView, pricesError: unknown = null) {
  const html = renderToStaticMarkup(
    <MarketDataView
      md={md}
      log={log}
      prices={prices}
      error={error}
      logError={null}
      pricesError={pricesError}
      onRetry={() => undefined}
      onRetryLog={() => undefined}
      onRetryPrices={() => undefined}
      actions={actions}
    />,
  )
  return { html, text: textOf(html) }
}

describe('Market Data page', () => {
  it('shows skeletons while the status is read, and the failure with its retry', () => {
    expect(draw(undefined).html).toContain('aria-busy="true"')
    expect(draw(undefined, undefined, new Error('engine stopped')).text).toContain('Could not read Market Data engine stopped Retry')
  })

  it('not set up: the set-up form, where the keys are kept, and what happens next', () => {
    const { html, text } = draw(marketData())
    expect(text).toContain('Set up Market Data')
    expect(text).toContain('Enter the Market Data API details your broker gave you.')
    expect(text).toContain('Test and connect')
    expect(text).toContain('kept in this computer’s key store')
    expect(text).toContain('What happens next')
    expect(text).toContain('logs in at 08:25 and downloads the list at 08:30 IST on each trading day by itself')
    // a secret is never echoed into the page
    expect(html).toContain('type="password"')
    expect(text).not.toContain('Reconnect')
  })

  it('no key store: says why Market Data stays off and does not offer to connect', () => {
    const problem = 'this computer has no key store that can keep the keys (Secret Service not running)'
    const { html, text } = draw(marketData({ connection: { state: 'no_key_store', problem }, key_store: { kind: 'system', problem } }))
    expect(text).toContain('This computer has no key store that can keep the keys (Secret Service not running). Market Data stays off')
    expect(html).toMatch(/<button[^>]*type="submit"[^>]*disabled=""/)
  })

  it('connected: the connection, stream and list cards with the day’s log, newest first', () => {
    const { text } = draw(connected())
    expect(text).toContain('Status Logged in since 08:25:03 IST')
    expect(text).toContain('Server https://md.example-broker.in')
    expect(text).toContain('Session valid until Tue 15 Dec, 08:25 IST')
    expect(text).toContain('Status Connected since 08:25:04 IST')
    expect(text).toContain('Subscriptions 308 in use, up to 442 of 1,000')
    expect(text).toContain('Status In use downloaded 08:30:07 IST')
    expect(text).toContain('Contracts 84,213 (NSE F&O 79,102 · BSE F&O 5,111)')
    expect(text).toContain('Changes 1 since Fri 11 Dec See Instruments')
    expect(text).toContain('Saved file 2026-12-14_xts.txt.gz 3.2 MB')
    expect(text).toContain('08:30:07 Instrument list downloaded 212 instruments')
    expect(text.indexOf('Instrument list downloaded')).toBeLessThan(text.indexOf('Logged in session valid'))
    expect(text).toContain('Reconnect')
  })

  it('an http:// server: the amber line in place of the help text, and the Not encrypted tag on the Connection card (ALG-11 H4)', () => {
    const NOT_ENCRYPTED =
      'Not encrypted: the key, the secret, the session and every price go over the network as plain text, where anyone on the way can read or change them. Use https:// if your broker offers it.'
    const form = (server: string) => textOf(renderToStaticMarkup(<SetUpForm keyStore={{ kind: 'system', problem: null }} server={server} onSubmit={async () => undefined} />))
    const plain = form('http://203.0.113.25:3000')
    expect(plain).toContain(NOT_ENCRYPTED)
    expect(plain).not.toContain('From your broker, with the Market Data API keys.')
    const encrypted = form('https://md.example-broker.in')
    expect(encrypted).toContain('From your broker, with the Market Data API keys.')
    expect(encrypted).not.toContain('Not encrypted')
    expect(draw(connected({ server: 'http://203.0.113.25:3000' })).text).toContain('Server http://203.0.113.25:3000 Not encrypted Session')
    expect(draw(connected()).text).not.toContain('Not encrypted')
  })

  it('an empty log says what will show there', () => {
    expect(draw(connected(), []).text).toContain('No Market Data events today')
  })

  it('key used elsewhere: stopped, why, and Reconnect', () => {
    const md = connected({
      connection: { state: 'key_in_use_elsewhere', since: '2026-12-14T05:11:07Z', reason: 'session ended' },
      session: null,
      stream: { state: 'off' },
      light: { level: 'error', text: 'Market Data: stopped, another program is using the key', code: 'key_in_use' },
    })
    const { text } = draw(md)
    expect(text).toContain('Stopped logging in at 10:41:07 IST: another program is using this Market Data key.')
    expect(text).toContain('Another login ended our session 3 times in 10 minutes.')
    expect(text).toContain('then press Reconnect. Prices are stale; nothing new opens.')
    expect(text).toContain('Session ended by another login')
  })

  it('login refused with stored keys: the server’s words, the trace id, Change keys and Connect', () => {
    const md = connected({
      connection: { state: 'login_refused', at: '2026-12-14T02:55:03Z', reason: 'Invalid secret key', trace_id: '7f1d2c3b' },
      session: null,
      stream: { state: 'off' },
      light: { level: 'error', text: 'Market Data: login refused', code: 'login_refused' },
    })
    const { text } = draw(md)
    expect(text).toContain('Login refused at 08:25:03 IST. The server said: “Invalid secret key”.')
    expect(text).toContain('Trace id 7f1d2c3b')
    expect(text).toContain('Change keys')
    expect(text).toContain('Connect')
  })

  it('stream lost: reconnecting, the tries so far and the next one', () => {
    const md = connected({
      stream: { state: 'reconnecting', since: '2026-12-14T05:11:07Z', reason: 'the server closed the connection', tries: 2, next_try_at: '2026-12-14T05:11:15Z' },
      light: { level: 'warn', text: 'Market Data: reconnecting the price stream', code: 'stream_reconnecting' },
    })
    expect(draw(md).text).toContain(
      'Stream lost at 10:41:07 IST: the server closed the connection. Reconnecting. 2 tries so far; the next at 10:41:15. Prices count as stale 60 s after their last update, and nothing new opens while they are stale.',
    )
    // rule H1: when it turns Data red, and once it has
    const turning = draw(connected({ ...md, down_turns_red_at: '2026-12-14T05:12:07Z' })).text
    expect(turning).toContain('while they are stale. Data turns red at 10:42:07 if the stream is still down.')
    const red = draw(connected({ ...md, down_turns_red_at: '2026-12-14T05:12:07Z', light: { level: 'error', text: 'Market Data: price stream down since 10:41:07', code: 'down_too_long' } })).text
    expect(red).toContain('while they are stale. Data is red: nothing new opens until it is back.')
  })

  it('no list by 09:15: nothing new opens, the tries and the next one, and Try now', () => {
    const md = connected({
      list: { state: 'failing', tries: 23, last_at: '2026-12-14T03:44:00Z', reason: 'refused', detail: 'HTTP 500 from the server', next_try_at: '2026-12-14T03:46:00Z', last_list_day: '2026-12-11' },
      light: { level: 'error', text: 'Market Data: no instrument list for today', code: 'no_list' },
    })
    const { text } = draw(md)
    expect(text).toContain('No instrument list for today. Nothing new opens until one passes its checks.')
    expect(text).toContain('23 tries since 08:30 IST. The last, at 09:14:00, failed: HTTP 500 from the server. Next try at 09:16:00.')
    expect(text).toContain('Try now')
    expect(text).toContain('Last good list Fri 11 Dec 2026 (not used today)')
  })

  it('connected with prices: the stream figures, the header’s spots and the option window around ATM', () => {
    const { html, text } = draw(connected(), LOG, null, pricesView())
    expect(text).toContain('Check now')
    // the Stream card (approved preview, state Connected)
    expect(text).toContain('Last tick 11:24:31.482 IST')
    expect(text).toContain('Last candle 11:23 IST (NIFTY 50, 1 minute)')
    expect(text).toContain('Updates 18,412 in the last minute')
    expect(text).toContain('PC clock within 1 s of the exchange')
    // the Spot prices card
    expect(text).toContain('The header shows NIFTY 50 and SENSEX; each picked instrument adds its own spot.')
    expect(text).toContain('NIFTY 50 NSE index 24,238.65 +101.40 (+0.42%) 24,137.25 11:24:31 Fresh')
    expect(text).toContain('SENSEX BSE index 79,912.40 +302.15 (+0.38%) 79,610.25 11:24:31 Fresh')
    // the option window: the new-trades expiry first, its info line, the 9 strikes nearest ATM
    expect(text).toContain('Option prices in the 4% window')
    expect(text).toContain('Calls and puts AlgoTrade streams for each picked instrument. Nothing is sent from here.')
    // the engine sends expiries by date; the tab for new trades comes first, as in the preview
    expect(text).toContain('Tue 22 Dec 2026 New trades today Tue 15 Dec 2026 Expiring tomorrow')
    expect(text).toContain('Spot 24,238.65 ATM 24250 4% window 23300 to 25200 Streaming 23200 to 25300 : 43 strikes, 86 options')
    expect(text).toContain('11:24:30 189.60 24250 176.35 11:24:31 13.25 Rules would choose')
    expect(text).toContain('11:24:30 100.35 24450 286.90 11:23:12 not used PE: no trade in 60 s')
    expect(text).toContain('Showing 9 of 43 strikes, nearest ATM. Show all A strike counts only if its call and put both traded in the last 60 s.')
    expect(text).not.toContain(' 24000 ')
    expect(text).not.toContain(' 24500 ')
    expect(html).toContain('role="tablist"')
  })

  it('market closed: closing prices, the day’s last trades and when the rules choose again', () => {
    const closed = pricesView({
      at: '2026-12-14T10:35:12Z',
      market_open: false,
      feed: { ...pricesView().feed, updates_last_minute: 0, clock: { state: 'not_checked' }, last_tick_at: '2026-12-14T10:00:00.912Z' },
      spots: [pricesView().spots[0]!, pricesView().spots[1]!].map((r) => ({ ...r, state: { state: 'closed' as const } })),
    })
    const { text } = draw(connected({ prices: { state: 'market_closed' } }), LOG, null, closed)
    expect(text).toContain('Updates none since the close')
    expect(text).toContain('PC clock not checked while the market is closed')
    expect(text).toContain('11:24:31 Close')
    expect(text).toContain('Close 24,238.65 ATM 24250')
    expect(text).toContain('Market closed: these are the day’s last trades. The rules choose nothing until 09:15 IST tomorrow.')
    // the raw difference stays visible, with no tags
    expect(text).toContain('11:24:30 100.35 24450 286.90 11:23:12 186.55')
    expect(text).not.toContain('Rules would choose')
  })

  it('stream down: the prices’ age, and no strike once every price is older than 60 s', () => {
    const md = connected({
      stream: { state: 'reconnecting', since: '2026-12-14T04:32:11Z', reason: 'the server closed the connection', tries: 5, next_try_at: '2026-12-14T04:33:12Z' },
      light: { level: 'warn', text: 'Market Data: stream lost at 10:02:11 IST, reconnecting', code: 'stream_reconnecting' },
    })
    const aging = pricesView({ feed: { ...pricesView().feed, last_tick_at: '2026-12-14T04:32:11.077Z', updates_last_minute: 0 } })
    const { text } = draw(md, LOG, null, aging)
    expect(text).toContain('Updates none since the stream stopped')
    expect(text).toContain('No updates since 10:02:11. These prices turn stale 60 s after their last trade; the strike choice then finds nothing.')

    const stale = strikeRows().map((r) => ({ ...r, verdict: r.verdict === 'outside_window' ? r.verdict : ('call_too_old' as const), call: null }))
    const allStale = pricesView({ windows: [{ ...pricesView().windows[0]!, expiries: [expiryWindow({ chosen: null, rows: stale })] }] })
    const kicked = draw(md, LOG, null, allStale).text
    expect(kicked).toContain('No strike: every price is older than 60 s.')
    expect(kicked).not.toContain('No updates since')
  })

  it('a spot that stops updating shows its age, then Stale, dimmed', () => {
    const view = pricesView({ spots: [{ ...pricesView().spots[0]!, state: { state: 'aging', seconds: 41 } }, { ...pricesView().spots[1]!, state: { state: 'stale' } }] })
    const { html, text } = draw(connected(), LOG, null, view)
    expect(text).toContain('11:24:31 41 s old')
    expect(text).toContain('11:24:31 Stale')
    expect(html).toMatch(/<tr[^>]*text-muted-foreground[^>]*>(?:(?!<\/tr>).)*SENSEX/)
  })

  it('no list yet: the option window waits for it; a list with nothing picked points to Instruments', () => {
    const noList = connected({ list: { state: 'waiting', from: '2026-12-14T03:00:00Z', last_list_day: '2026-12-11' } })
    const waiting = draw(noList, LOG, null, pricesView({ windows: [] })).text
    expect(waiting).toContain('Waiting for today’s instrument list Option prices stream once AlgoTrade knows today’s strikes and expiries. Spot prices already stream.')
    expect(waiting).toContain('Subscriptions 308 in use (spot only)')
    const nothing = draw(connected({ picks: [] }), LOG, null, pricesView({ windows: [] })).text
    expect(nothing).toContain('No instrument picked')
    expect(nothing).toContain('Open Instruments')
  })

  it('strikes subscribing: how far they are, when the next request goes and why it waits, then why one goes again (rule P5)', () => {
    const requests: RequestsView = { next_at: '2026-12-14T05:54:41Z', per_request: 100, seconds_apart: 10, problem: null }
    const md = connected({
      picks: [pick('NSE', 'NIFTY', { readiness: { state: 'subscribing', reason: 'strikes subscribing (1 of 2 requests sent)' }, streaming: 99 })],
      requests,
    })
    const { html, text } = draw(md, LOG, null, pricesView({ windows: [] }))
    expect(text).toContain(
      'NIFTY: strikes subscribing (1 of 2 requests sent) The next request goes at 11:24:41 IST. Your broker’s server takes up to 100 instruments per request, sent 10 s apart. No strike of NIFTY is chosen until all of them stream.',
    )
    expect(text).not.toContain('No instrument picked')
    expect(html).toMatch(/data-slot="empty"[^>]*role="status"/)

    const problem = { refused: true, reason: 'too many subscription requests (e-apirl-0004)' }
    const refused = draw({ ...md, requests: { ...requests, next_at: '2026-12-14T05:54:51Z', problem } }, LOG, null, pricesView({ windows: [] })).text
    expect(refused).toContain(
      'NIFTY: strikes subscribing (1 of 2 requests sent) The server refused the last request: too many subscription requests (e-apirl-0004). It is sent again at 11:24:51 IST. No strike of NIFTY is chosen until all of them stream.',
    )
  })

  it('every picked instrument has its button in the option window, whether its strikes stream yet or not', () => {
    const buttons = (html: string) => textOf(/aria-label="Picked instrument"[^>]*>(.*?)<\/div>/.exec(html)?.[1] ?? 'none').trim()
    const subscribing = pick('BSE', 'SENSEX', { readiness: { state: 'subscribing', reason: 'strikes subscribing (0 of 2 requests sent)' } })
    const { html, text } = draw(connected({ picks: [pick('NSE', 'NIFTY'), subscribing] }), LOG, null, pricesView())
    expect(buttons(html)).toBe('NIFTY SENSEX')
    expect(text).toContain('Tue 22 Dec 2026 New trades today')
    expect(text).not.toContain('SENSEX: strikes subscribing')
    // the first picked one shows until another is pressed
    const first = draw(connected({ picks: [subscribing, pick('NSE', 'NIFTY')] }), LOG, null, pricesView())
    expect(buttons(first.html)).toBe('SENSEX NIFTY')
    expect(first.text).toContain('SENSEX: strikes subscribing (0 of 2 requests sent)')
    expect(first.text).not.toContain('New trades today')
  })

  it('a picked instrument that is not ready for another reason says which; a ready one loads its prices', () => {
    const option = (readiness: Readiness) => draw(connected({ picks: [pick('NSE', 'NIFTY', { readiness })] }), LOG, null, pricesView({ windows: [] }))
    expect(option({ state: 'waiting', reason: 'waiting for its spot price' }).text).toContain('NIFTY: waiting for its spot price')
    const reasons = ['3 of its rows in the list could not be read', 'no expiry is left for new trades today']
    expect(option({ state: 'not_tradable', reasons }).text).toContain(`NIFTY: ${reasons.join('; ')}`)
    const reason = 'XTS refused its subscriptions: Invalid instrument (e-instrument-0001)'
    const refused = option({ state: 'not_streaming', reason }).text
    expect(refused).toContain(`NIFTY: ${reason}`)
    expect(refused).not.toContain('The next request goes')
    const ready = option({ state: 'ready' })
    expect(ready.html).toContain('aria-busy="true"')
    expect(ready.text).not.toContain('No instrument picked')
  })

  it('prices loading, then failed with its retry', () => {
    expect(draw(connected()).text).toContain('Last tick —')
    const failed = draw(connected(), LOG, null, undefined, new Error('engine stopped')).text
    expect(failed).toContain('Could not read the prices engine stopped Retry')
    expect(failed).toContain('Could not read the option prices engine stopped Retry')
  })
})

describe('Check now results (approved dialog)', () => {
  const body = (run: Parameters<typeof CheckBody>[0]['run']) => textOf(renderToStaticMarkup(<CheckBody run={run} />))

  it('a row per check with its badge and what it found, the bold parts in bold', () => {
    const html = renderToStaticMarkup(<CheckBody run={{ state: 'done', report: checkReport() }} />)
    const text = textOf(html)
    expect(text).toContain('Session Pass Valid until Tue 15 Dec, 08:25 IST . The server answered in 84 ms.')
    expect(text).toContain('Trading calendar Warning Today is a trading day. The 2027 holiday file is missing : it is needed before Fri 1 Jan 2027.')
    expect(text).toContain('PC clock Pass Within 1 s of the exchange.')
    expect(html).toContain('<b class="font-medium text-foreground">2027 holiday file is missing</b>')
  })

  it('names every check while they run', () => {
    expect(body({ state: 'checking' })).toBe(' Session Checking Stream Checking Subscriptions Checking Last tick Checking Today’s list Checking Trading calendar Checking PC clock Checking ')
  })

  it('says why the checks could not run, with the trace id', () => {
    const error = new EngineError({ type: 'about:blank', title: 'Unavailable', status: 503, detail: 'Market Data is busy or stopping. Try again in a moment.', code: 'market_data.unavailable', trace_id: '7f3c9a1e' })
    expect(body({ state: 'failed', error })).toContain('Could not run the checks Market Data is busy or stopping. Try again in a moment. Trace id 7f3c9a1e')
  })
})
