// The Market Data page in the states of its approved preview that part 5b builds (brief ALG-5 test plan): set-up,
// no key store, connected with its three cards and the log, and each banner. Drawn from plain values with React's
// own server renderer, so no browser is needed.
import { renderToStaticMarkup } from 'react-dom/server'
import { describe, expect, it } from 'vitest'
import type { LogRow, MarketDataStatus } from '@/lib/engine/types'
import { connected, marketData } from '@/test/rows'
import { MarketDataView, type MarketDataActions } from './MarketDataPage'

const ENTITY: Record<string, string> = { lt: '<', gt: '>', amp: '&', quot: '"', '#x27': "'" }

const actions: MarketDataActions = {
  setUp: async () => undefined,
  connect: () => undefined,
  reconnect: () => undefined,
  retryNow: () => undefined,
  disconnect: async () => undefined,
  busy: false,
}

const LOG: LogRow[] = [
  { event_id: 3, at: '2026-12-14T03:00:07Z', event: 'instrument_list.downloaded', detail: '212 instruments, 84,213 contracts, 1 change', trace_id: 'c3' },
  { event_id: 2, at: '2026-12-14T02:55:04Z', event: 'market_data.stream_connected', detail: '', trace_id: 'b2' },
  { event_id: 1, at: '2026-12-14T02:55:03Z', event: 'market_data.logged_in', detail: 'session valid until Tue 15 Dec, 08:25 IST', trace_id: 'a1' },
]

function draw(md?: MarketDataStatus, log: LogRow[] | undefined = LOG, error: unknown = null) {
  const html = renderToStaticMarkup(
    <MarketDataView md={md} log={log} error={error} logError={null} onRetry={() => undefined} onRetryLog={() => undefined} actions={actions} />,
  )
  const text = html
    .replace(/<[^>]+>/g, ' ')
    .replace(/\s+/g, ' ')
    .replace(/&(lt|gt|amp|quot|#x27);/g, (_, name: string) => ENTITY[name]!)
  return { html, text }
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

  it('an empty log says what will show there', () => {
    expect(draw(connected(), []).text).toContain('No Market Data events today')
  })

  it('key used elsewhere: stopped, why, and Reconnect', () => {
    const md = connected({
      connection: { state: 'key_in_use_elsewhere', since: '2026-12-14T05:11:07Z', reason: 'session ended' },
      session: null,
      stream: { state: 'off' },
      light: { level: 'error', text: 'Market Data: stopped, another program is using the key' },
    })
    const { text } = draw(md)
    expect(text).toContain('Stopped logging in at 10:41:07 IST: another program is using this Market Data key.')
    expect(text).toContain('Another login ended our session 3 times in 10 minutes.')
    expect(text).toContain('Session ended by another login')
  })

  it('login refused with stored keys: the server’s words, the trace id, Change keys and Connect', () => {
    const md = connected({
      connection: { state: 'login_refused', at: '2026-12-14T02:55:03Z', reason: 'Invalid secret key', trace_id: '7f1d2c3b' },
      session: null,
      stream: { state: 'off' },
      light: { level: 'error', text: 'Market Data: login refused' },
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
      light: { level: 'warn', text: 'Market Data: reconnecting the price stream' },
    })
    expect(draw(md).text).toContain('Stream lost at 10:41:07 IST: the server closed the connection. Reconnecting. 2 tries so far; the next at 10:41:15.')
  })

  it('no list by 09:15: nothing new opens, the tries and the next one, and Try now', () => {
    const md = connected({
      list: { state: 'failing', tries: 23, last_at: '2026-12-14T03:44:00Z', reason: 'refused', detail: 'HTTP 500 from the server', next_try_at: '2026-12-14T03:46:00Z', last_list_day: '2026-12-11' },
      light: { level: 'error', text: 'Market Data: no instrument list for today' },
    })
    const { text } = draw(md)
    expect(text).toContain('No instrument list for today. Nothing new opens until one passes its checks.')
    expect(text).toContain('23 tries since 08:30 IST. The last, at 09:14:00, failed: HTTP 500 from the server. Next try at 09:16:00.')
    expect(text).toContain('Try now')
    expect(text).toContain('Last good list Fri 11 Dec 2026 (not used today)')
  })
})
