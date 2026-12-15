// The Market Data words (brief ALG-5 part 5b, approved previews): badges, the connection log's lines, the changes
// since the last list, the Data light's tone and the Dashboard's Market Data signal.
import { describe, expect, it } from 'vitest'
import type { ChangeRow } from '@/lib/engine/types'
import { connected, marketData } from '@/test/rows'
import { changeWhat, connectionBadge, lightTone, listBadge, logLine, logTitle, marketDataSignal, rowStatusBadge, streamBadge } from './marketWords'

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

describe('connection log', () => {
  it('names each event, and keeps the code of one it does not know', () => {
    expect(logTitle('instrument_list.downloaded')).toBe('Instrument list downloaded')
    expect(logTitle('market_data.something_new')).toBe('market_data.something_new')
  })

  it('writes the status bar line with Market Data in front of its own events', () => {
    expect(logLine({ event: 'market_data.logged_in', detail: 'session valid until 08:25 IST tomorrow' })).toBe('Market Data logged in, session valid until 08:25 IST tomorrow')
    expect(logLine({ event: 'instrument_list.downloaded', detail: '' })).toBe('Instrument list downloaded')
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
    expect(marketDataSignal(connected())).toEqual({ tone: 'success', word: 'Connected', detail: "Connected, today's list in use" })
    const lost = connected({
      stream: { state: 'reconnecting', since: '2026-12-14T05:11:07Z', reason: 'closed', tries: 1, next_try_at: '2026-12-14T05:11:11Z' },
      light: { level: 'warn', text: 'Market Data: reconnecting the price stream' },
    })
    expect(marketDataSignal(lost)).toEqual({ tone: 'warning', word: 'Reconnecting', detail: 'Reconnecting the price stream' })
    const noList = connected({
      list: { state: 'failing', tries: 23, last_at: '2026-12-14T03:44:00Z', reason: 'refused', detail: 'HTTP 500', next_try_at: '2026-12-14T03:46:00Z', last_list_day: '2026-12-11' },
      light: { level: 'error', text: 'Market Data: no instrument list for today' },
    })
    expect(marketDataSignal(noList)).toEqual({ tone: 'destructive', word: 'No list today', detail: 'No instrument list for today' })
  })

  it('names the connection otherwise', () => {
    const refused = marketData({
      keys_stored: true,
      connection: { state: 'login_refused', at: '2026-12-14T02:55:03Z', reason: 'Invalid secret', trace_id: '0f3c' },
      light: { level: 'error', text: 'Market Data: login refused' },
    })
    expect(marketDataSignal(refused)).toEqual({ tone: 'destructive', word: 'Login refused', detail: 'Login refused' })
  })
})
