// The Market Data words (brief ALG-5 parts 5b and 5c, approved previews): badges, the connection log's lines, the
// changes since the last list, the Data light's tone, the Dashboard's Market Data signal, the header tickers, and the
// price cards' and Check now's words.
import { describe, expect, it } from 'vitest'
import type { ChangeRow, TickersView } from '@/lib/engine/types'
import { checkReport, connected, expiryWindow, marketData, pricesView, spotRow, strikeRows } from '@/test/rows'
import {
  boldParts,
  changeWhat,
  checkBadge,
  checkSummary,
  clockWords,
  closedNote,
  connectionBadge,
  expiryRoleBadge,
  lightTone,
  listBadge,
  logLine,
  logTitle,
  marketDataSignal,
  nearestRows,
  noStrikeNote,
  readinessBadge,
  reconnectNote,
  rowStatusBadge,
  signedChange,
  signedPercent,
  spotBadge,
  streamBadge,
  strikeTag,
  subscribingNote,
  tickerNote,
  tookWords,
  updatesWords,
} from './marketWords'

const change = (over: Partial<ChangeRow>): ChangeRow => ({
  exchange: 'NSE',
  name: 'NIFTY',
  change: 'lot_size',
  from_expiry: null,
  before: '65',
  after: '75',
  expiries: [],
  picked: true,
  ...over,
})

describe('connection, stream and list badges', () => {
  it('says each connection state in a word, with since when in IST', () => {
    expect(connectionBadge({ state: 'connected', since: '2026-12-14T02:55:03Z' })).toEqual({ tone: 'success', word: 'Logged in', since: 'since 08:25:03 IST' })
    expect(connectionBadge({ state: 'retrying', since: '2026-12-14T02:55:03Z', reason: 'timed out', next_try_at: '2026-12-14T02:56:03Z' })).toEqual({
      tone: 'warning',
      word: 'Retrying',
      since: 'next try 08:26:03 IST',
    })
    expect(connectionBadge({ state: 'key_in_use_elsewhere', since: '2026-12-14T05:11:07Z', reason: 'x' }).word).toBe('Stopped')
    expect(connectionBadge({ state: 'not_set_up' })).toEqual({ tone: 'neutral', word: 'Not set up' })
  })

  it('says the stream and the list state', () => {
    expect(streamBadge({ state: 'reconnecting', since: '2026-12-14T05:11:07Z', reason: 'closed', tries: 0, next_try_at: '2026-12-14T05:11:09Z' }).word).toBe('Reconnecting')
    expect(listBadge({ state: 'failing', tries: 3, last_at: '2026-12-14T03:04:00Z', reason: 'refused', detail: 'HTTP 500', next_try_at: null, last_list_day: '2026-12-11' })).toEqual({
      tone: 'destructive',
      word: 'Missing',
      note: 'retrying every 2 minutes',
    })
    expect(listBadge({ state: 'waiting', from: null, last_list_day: null }).note).toBe('downloaded once Market Data is connected')
  })

  it('leaves a tradable instrument that is not picked without a badge ("Not picked")', () => {
    expect(rowStatusBadge({ state: 'not_picked' })).toBeNull()
    expect(rowStatusBadge({ state: 'not_tradable', reasons: ['Expiry Fri 25 Dec 2026 falls on a holiday.'] })).toEqual({
      tone: 'destructive',
      word: 'Not tradable',
      why: 'Expiry Fri 25 Dec 2026 falls on a holiday.',
    })
    expect(rowStatusBadge({ state: 'picked', readiness: { state: 'ready' } })).toEqual({ tone: 'success', word: 'Ready' })
  })
})

describe('strikes still subscribing (rule P5, approved preview v3)', () => {
  const requests = { next_at: '2026-12-22T03:50:41Z', per_request: 100, seconds_apart: 10, problem: null }
  const RULE = 'No strike of NIFTY is chosen until all of them stream.'

  it('count as waiting, with how far they are on hover (rule I3)', () => {
    const reason = 'strikes subscribing (1 of 2 requests sent)'
    expect(readinessBadge({ state: 'subscribing', reason })).toEqual({ tone: 'warning', word: 'Waiting', why: reason })
    expect(rowStatusBadge({ state: 'picked', readiness: { state: 'subscribing', reason } })?.why).toBe(reason)
  })

  it('say when the next request goes and the broker’s limits that make it wait', () => {
    expect(subscribingNote('NIFTY', requests)).toBe(
      `The next request goes at 09:20:41 IST. Your broker’s server takes up to 100 instruments per request, sent 10 s apart. ${RULE}`,
    )
    expect(subscribingNote('NIFTY', null)).toBe(RULE)
  })

  it('say why the last request goes again and when, in the server’s words', () => {
    const again = (refused: boolean, reason: string) => subscribingNote('NIFTY', { ...requests, next_at: '2026-12-22T03:50:51Z', problem: { refused, reason } })
    expect(again(true, 'too many subscription requests (e-apirl-0004)')).toBe(
      `The server refused the last request: too many subscription requests (e-apirl-0004). It is sent again at 09:20:51 IST. ${RULE}`,
    )
    expect(again(false, 'no answer within 15 s')).toBe(`The last request failed: no answer within 15 s. It is sent again at 09:20:51 IST. ${RULE}`)
  })
})

describe('connection log', () => {
  it('names each event, and keeps the code of one it does not know', () => {
    expect(logTitle('instrument_list.downloaded')).toBe('Instrument list downloaded')
    expect(logTitle('market_data.something_new')).toBe('market_data.something_new')
  })

  it('writes the status bar line with Market Data in front of its own events', () => {
    expect(logLine({ event: 'market_data.logged_in', detail: 'session valid until 08:25 IST tomorrow' })).toBe('Market Data logged in, session valid until 08:25 IST tomorrow')
    expect(logLine({ event: 'instrument_list.downloaded', detail: '' })).toBe('Instrument list downloaded')
    // the approved words of ALG-15
    expect(logLine({ event: 'market_data.stream_connected', detail: '182 subscriptions to send in 2 requests, 10 s apart' })).toBe(
      'Market Data stream connected, 182 subscriptions to send in 2 requests, 10 s apart',
    )
    expect(logLine({ event: 'market_data.subscribe_failed', detail: 'NIFTY: too many subscription requests (e-apirl-0004); next try 09:20:51' })).toBe(
      'Market Data subscription refused, NIFTY: too many subscription requests (e-apirl-0004); next try 09:20:51',
    )
  })

  it('keeps a word in capitals as it is inside the sentence', () => {
    expect(logLine({ event: 'market_data.clock_behind', detail: 'price times run 5 s ahead of the PC clock' })).toBe('Market Data PC clock behind, price times run 5 s ahead of the PC clock')
  })
})

describe('changes since the last list', () => {
  it('names the change and the expiry it starts from', () => {
    expect(changeWhat(change({ from_expiry: '2027-02-23' }))).toBe('Lot size from the 23 Feb 2027 expiry')
    expect(changeWhat(change({}))).toBe('Lot size')
    expect(changeWhat(change({ change: 'expiries_added', before: null, after: null, expiries: ['2026-12-22', '2027-03-30'] }))).toBe('New expiries: Tue 22 Dec, Tue 30 Mar')
    expect(changeWhat(change({ change: 'instrument_gone', before: null, after: null }))).toBe('Gone from the list')
  })
})

describe('Data light and Dashboard signal', () => {
  it('turns the engine’s error level into the red light', () => {
    expect(lightTone('error')).toBe('bad')
    expect(lightTone('warn')).toBe('warn')
  })

  it('says Starting until the status is read, then Not set up', () => {
    expect(marketDataSignal(null).word).toBe('Starting')
    expect(marketDataSignal(marketData())).toEqual({ tone: 'neutral', word: 'Not set up', detail: 'Set up in Connections > Market Data' })
  })

  it('says Connected on the light’s tone, Reconnecting while the stream is lost, and No list today at 09:15 without a list', () => {
    expect(marketDataSignal(connected({ prices: { state: 'not_streaming' } }))).toEqual({ tone: 'success', word: 'Connected', detail: 'Connected, prices fresh, today’s list in use' })
    const lost = connected({
      stream: { state: 'reconnecting', since: '2026-12-14T05:11:07Z', reason: 'closed', tries: 1, next_try_at: '2026-12-14T05:11:11Z' },
      light: { level: 'warn', text: 'Market Data: reconnecting the price stream', code: 'stream_reconnecting' },
    })
    expect(marketDataSignal(lost)).toEqual({ tone: 'warning', word: 'Reconnecting', detail: 'Reconnecting the price stream' })
    const noList = connected({
      list: { state: 'failing', tries: 23, last_at: '2026-12-14T03:44:00Z', reason: 'refused', detail: 'HTTP 500', next_try_at: '2026-12-14T03:46:00Z', last_list_day: '2026-12-11' },
      light: { level: 'error', text: 'Market Data: no instrument list for today', code: 'no_list' },
    })
    expect(marketDataSignal(noList)).toEqual({ tone: 'destructive', word: 'No list today', detail: 'No instrument list for today' })
  })

  it('names the connection otherwise', () => {
    const refused = marketData({
      keys_stored: true,
      connection: { state: 'login_refused', at: '2026-12-14T02:55:03Z', reason: 'Invalid secret', trace_id: '0f3c' },
      light: { level: 'error', text: 'Market Data: login refused', code: 'login_refused' },
    })
    expect(marketDataSignal(refused)).toEqual({ tone: 'destructive', word: 'Login refused', detail: 'Login refused' })
  })
})

describe('Dashboard signal with live prices (rule P3)', () => {
  it('says Fresh with the newest spot update, and the state of stale, still or clock-ahead prices', () => {
    expect(marketDataSignal(connected(), '2026-12-14T05:54:31Z').word).toBe('Fresh · 11:24:31')
    expect(marketDataSignal(connected()).word).toBe('Fresh')
    const stale = connected({ prices: { state: 'stale', name: 'NIFTY 50', since: '2026-12-14T05:11:07Z' }, light: { level: 'error', text: 'Market Data: prices stale, NIFTY 50 not updated since 10:41:07 IST', code: 'prices_stale' } })
    expect(marketDataSignal(stale)).toEqual({ tone: 'destructive', word: 'Stale', detail: 'Prices stale, NIFTY 50 not updated since 10:41:07 IST' })
    expect(marketDataSignal(connected({ prices: { state: 'not_moving' } })).word).toBe('Not moving')
    expect(marketDataSignal(connected({ prices: { state: 'clock_behind' } })).word).toBe('Check the PC clock')
    expect(marketDataSignal(connected({ prices: { state: 'opening' } })).word).toBe('Opening')
    expect(marketDataSignal(connected({ prices: { state: 'spot_ended' } }), '2026-12-14T09:59:59Z').word, 'brief ALG-24 N5').toBe('Connected')
  })
})

describe('header tickers', () => {
  const view = (over: Partial<TickersView> = {}): TickersView => ({ at: '2026-12-14T05:54:31Z', market_open: true, tickers: pricesView().spots, ...over })

  it('show a signed, coloured change, with nothing more while prices are fresh', () => {
    expect(signedPercent('0.42')).toBe('+0.42%')
    expect(signedPercent('-0.31')).toBe('−0.31%')
    expect(signedPercent('0.00')).toBe('0.00%')
    expect(tickerNote(view())).toEqual({ title: 'Spot prices from Market Data, updated 11:24:31 IST' })
  })

  it('say how old the prices are when they lag, Stale past 60 s, and Close after the close (approved preview)', () => {
    const lag = view({ tickers: [spotRow('NIFTY 50', { updated_at: '2026-12-14T04:32:11Z', state: { state: 'aging', seconds: 41 } })] })
    expect(tickerNote(lag)).toEqual({ note: '41 s ago', title: 'No updates since 10:02:11 IST' })
    const stale = view({ tickers: [spotRow('NIFTY 50', { updated_at: '2026-12-14T05:11:07Z', state: { state: 'stale' } })] })
    expect(tickerNote(stale)).toEqual({ note: 'stale since 10:41:07', title: 'Prices stopped updating at 10:41:07 IST' })
    const ended = view({ at: '2026-12-14T10:06:00Z', tickers: [spotRow('NIFTY 50', { updated_at: '2026-12-14T09:59:59Z', state: { state: 'ended' } })] })
    expect(tickerNote(ended), 'brief ALG-24 N5').toEqual({ note: 'ended 15:30', title: 'Spot ended at 15:30 IST; options trade until 15:45 IST' })
    expect(tickerNote(view({ market_open: false }))).toEqual({ note: 'Close', title: 'Market closed: closing prices' })
    expect(tickerNote(view({ tickers: [spotRow('NIFTY 50', { price: null, updated_at: null })] }))).toEqual({ title: 'Prices start once Market Data has connected' })
    expect(tickerNote(undefined)).toEqual({ title: 'Prices start once Market Data has connected' })
  })
})

describe('price cards', () => {
  it('give a spot’s change since the previous close with its sign', () => {
    expect(signedChange('101.40', '0.42')).toEqual({ text: '+101.40 (+0.42%)', direction: 'up' })
    expect(signedChange('-12.5', '-0.05')).toEqual({ text: '−12.50 (−0.05%)', direction: 'down' })
    expect(signedChange('0.00', '0.00')).toEqual({ text: '0.00 (0.00%)', direction: 'flat' })
    expect(signedChange(null, null)).toBeNull()
  })

  it('give a spot’s freshness: Fresh up to 10 s, then its age, then Stale (rule P3)', () => {
    expect(spotBadge({ state: 'fresh' })).toEqual({ tone: 'success', word: 'Fresh' })
    expect(spotBadge({ state: 'aging', seconds: 41 })).toEqual({ tone: 'warning', word: '41 s old' })
    expect(spotBadge({ state: 'stale' })).toEqual({ tone: 'destructive', word: 'Stale' })
    expect(spotBadge({ state: 'ended' })).toEqual({ tone: 'neutral', word: 'Ended 15:30' })
    expect(spotBadge({ state: 'closed' })).toEqual({ tone: 'neutral', word: 'Close' })
    expect(spotBadge({ state: 'ahead_of_clock' })).toEqual({ tone: 'destructive', word: 'Check the PC clock' })
  })

  it('say the Stream card’s update count and the PC clock check (rules H3, P7)', () => {
    const feed = pricesView().feed
    expect(updatesWords(feed, true, true)).toEqual({ count: '18,412', text: ' in the last minute' })
    expect(updatesWords({ ...feed, spot_only: true, updates_last_minute: 61 }, true, true)).toEqual({ count: '61', text: ' in the last minute (spot only)' })
    expect(updatesWords({ ...feed, updates_last_minute: 0 }, true, false).text).toBe('none since the stream stopped')
    expect(updatesWords({ ...feed, updates_last_minute: 0 }, false, true).text).toBe('none since the close')
    expect(clockWords({ state: 'within' }, true)).toEqual({ text: 'within 1 s of the exchange' })
    expect(clockWords({ state: 'behind', seconds: 7, too_far: true }, true)).toEqual({ text: '7 s behind the exchange: check the PC clock', tone: 'destructive' })
    expect(clockWords({ state: 'behind', seconds: 3, too_far: false }, true)).toEqual({ text: '3 s behind the exchange', tone: 'warning' })
    expect(clockWords({ state: 'not_checked' }, false).text).toBe('not checked while the market is closed')
  })

  it('show the 9 strikes nearest ATM, as many above as below, held inside the list at its ends', () => {
    const rows = strikeRows()
    expect(nearestRows(rows, '24250').map((r) => r.strike)).toEqual(['24050', '24100', '24150', '24200', '24250', '24300', '24350', '24400', '24450'])
    expect(nearestRows(rows, '24250.00')[4]!.strike).toBe('24250')
    expect(nearestRows(rows, '24262.5')[4]!.strike).toBe('24300')
    expect(nearestRows(rows, '23200')[0]!.strike).toBe('23200')
    expect(nearestRows(rows, '25300').at(-1)!.strike).toBe('25300')
    expect(nearestRows(rows, null)).toHaveLength(9)
    expect(nearestRows(rows.slice(0, 5), '24250')).toHaveLength(5)
  })

  it('tag the strike the rules would choose, and why others are left out, only while the market is open (rule P7)', () => {
    const rows = strikeRows()
    const e = expiryWindow()
    const at = (strike: string) => rows.find((r) => r.strike === strike)!
    expect(strikeTag(at('24250'), e, true)).toEqual({ tone: 'success', word: 'Rules would choose', dim: false })
    expect(strikeTag(at('24250'), e, false)).toBeNull()
    expect(strikeTag(at('24250'), expiryWindow({ chooses: false }), true)).toBeNull()
    expect(strikeTag(at('24300'), e, true)).toBeNull()
    expect(strikeTag(at('24450'), e, true)).toEqual({ tone: 'neutral', word: 'PE: no trade in 60 s', dim: true })
    expect(strikeTag({ ...at('24300'), verdict: 'call_too_old', put: null }, e, true)).toEqual({ tone: 'destructive', word: 'Stale', dim: true })
    expect(strikeTag({ ...at('24300'), verdict: 'no_put', put: null }, e, true)).toEqual({ tone: 'neutral', word: 'PE: no trade yet', dim: true })
    expect(strikeTag(at('23200'), e, true)).toEqual({ tone: 'neutral', word: 'Outside the 4% window', dim: true })
    expect(strikeTag({ ...at('24300'), verdict: 'call_ahead_of_clock' }, e, true)?.word).toBe('Check the PC clock')
  })

  it('name an expiry tab’s role today (approved preview)', () => {
    expect(expiryRoleBadge({ role: 'new_trades', expiry: '2026-12-22' }, '2026-12-14')).toEqual({ tone: 'success', word: 'New trades today' })
    expect(expiryRoleBadge({ role: 'expiring_next_trading_day', expiry: '2026-12-15' }, '2026-12-14')).toEqual({ tone: 'warning', word: 'Expiring tomorrow' })
    expect(expiryRoleBadge({ role: 'expiring_next_trading_day', expiry: '2026-12-21' }, '2026-12-18')).toEqual({ tone: 'warning', word: 'Expiring Mon 21 Dec' })
    expect(expiryRoleBadge({ role: 'expiring_today', expiry: '2026-12-15' }, '2026-12-15')).toEqual({ tone: 'warning', word: 'Expiring today' })
    expect(expiryRoleBadge({ role: null, expiry: '2026-12-29' }, '2026-12-14')).toBeNull()
  })

  it('say when the rules choose again while the market is closed: after the close, before the open, over a weekend', () => {
    const after = closedNote('2026-12-14T10:35:12Z', '2026-12-15T03:45:00Z', '2026-12-14T09:59:59Z')
    expect(after).toBe('Market closed: these are the day’s last trades. The rules choose nothing until 09:15 IST tomorrow.')
    const before = closedNote('2026-12-15T03:10:00Z', '2026-12-15T03:45:00Z', '2026-12-14T09:59:59Z')
    expect(before).toBe('Market not open yet: these are the last trades of Mon 14 Dec. The rules choose nothing until 09:15 IST.')
    const early = closedNote('2026-12-15T03:10:00Z', '2026-12-15T03:45:00Z', '2026-12-15T03:09:58Z')
    expect(early).toBe('Market not open yet: these are the latest trades. The rules choose nothing until 09:15 IST.')
    const weekend = closedNote('2026-12-19T06:00:00Z', '2026-12-21T03:45:00Z', '2026-12-18T09:59:58Z')
    expect(weekend).toBe('Market closed: these are the last trades of Fri 18 Dec. The rules choose nothing until 09:15 IST on Mon 21 Dec.')
    expect(closedNote('2026-12-19T06:00:00Z', null, null)).toBe('Market closed: no trades yet. The rules choose nothing until the market opens.')
  })

  it('say why there is no strike, and what a stream down means for the prices', () => {
    const stale = strikeRows().map((r) => (r.verdict === 'outside_window' ? r : { ...r, verdict: 'put_too_old' as const }))
    expect(noStrikeNote(expiryWindow({ chosen: null, rows: stale }), true)).toBe('every price is older than 60 s.')
    const clock = strikeRows().map((r) => ({ ...r, verdict: r.strike === '24250' ? ('call_ahead_of_clock' as const) : ('no_call' as const) }))
    expect(noStrikeNote(expiryWindow({ chosen: null, rows: clock }), true)).toBe('price times are ahead of the PC clock; check the PC clock.')
    expect(noStrikeNote(expiryWindow({ chosen: null, rows: clock.map((r) => ({ ...r, verdict: 'no_call' as const })) }), true)).toBe(
      'no strike in the window has a call and a put that both traded in the last 60 s.',
    )
    expect(noStrikeNote(expiryWindow(), true)).toBeNull()
    expect(noStrikeNote(expiryWindow({ chosen: null, rows: stale }), false)).toBeNull()
    expect(noStrikeNote(expiryWindow({ chosen: null, chooses: false, rows: stale }), true)).toBeNull()
    expect(reconnectNote('2026-12-14T04:32:11Z')).toBe('No updates since 10:02:11. These prices turn stale 60 s after their last trade; the strike choice then finds nothing.')
    expect(reconnectNote(null)).toMatch(/^No updates yet\. /)
  })
})

describe('Check now words (approved dialog)', () => {
  it('count the results, leaving out the counts of none', () => {
    expect(checkSummary(checkReport())).toBe('Checked at 11:24:33 IST. 6 pass, 1 warning.')
    const down = checkReport({
      checked_at: '2026-12-14T04:32:52Z',
      checks: checkReport().checks.map((c, i) => ({ ...c, state: i < 3 ? ('pass' as const) : i < 6 ? ('warning' as const) : ('fail' as const) })),
    })
    expect(checkSummary(down)).toBe('Checked at 10:02:52 IST. 3 pass, 3 warnings, 1 fail.')
    const closed = checkReport({ checks: checkReport().checks.map((c) => ({ ...c, state: c.code === 'clock' ? ('not_checked' as const) : ('pass' as const) })) })
    expect(checkSummary(closed)).toBe('Checked at 11:24:33 IST. 6 pass, 1 not checked.')
  })

  it('give each result its badge, the time taken, and the bold parts', () => {
    expect(checkBadge('pass')).toEqual({ tone: 'success', word: 'Pass' })
    expect(checkBadge('warning')).toEqual({ tone: 'warning', word: 'Warning' })
    expect(checkBadge('fail')).toEqual({ tone: 'destructive', word: 'Fail' })
    expect(checkBadge('not_checked')).toEqual({ tone: 'neutral', word: 'Not checked' })
    expect(tookWords(84)).toBe('Took 0.1 s')
    expect(tookWords(1240)).toBe('Took 1.3 s')
    expect(boldParts('The **2027 holiday file is missing**: needed.')).toEqual([
      { text: 'The ', bold: false },
      { text: '2027 holiday file is missing', bold: true },
      { text: ': needed.', bold: false },
    ])
    expect(boldParts('**7 s behind.** Then more.')).toEqual([
      { text: '7 s behind.', bold: true },
      { text: ' Then more.', bold: false },
    ])
  })
})

