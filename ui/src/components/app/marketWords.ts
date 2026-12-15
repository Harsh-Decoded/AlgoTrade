// What the Market Data service's states mean, in words (brief ALG-5 part 5b, approved previews): the connection,
// stream and list badges, a picked instrument's readiness, the connection log's event names, the changes since the
// last list, the header's Data light and the Dashboard's Market Data signal. Pure, unit-tested.
import type { LightTone } from './lights'
import type { Tone } from './badges'
import { fmtClock, fmtLongDate, fmtShortDate } from '@/lib/format'
import type { ChangeRow, Connection, LightLevel, ListView, MarketDataStatus, Readiness, RowStatus, StreamView } from '@/lib/engine/types'

export type Badge = { tone: Tone; word: string }

/** The Connection card's Status: a badge and since when. */
export function connectionBadge(c: Connection): Badge & { since?: string } {
  switch (c.state) {
    case 'not_set_up':
      return { tone: 'neutral', word: 'Not set up' }
    case 'no_key_store':
      return { tone: 'destructive', word: 'No key store' }
    case 'waiting':
      return { tone: 'neutral', word: 'Waiting', since: `next login ${fmtClock(c.next_login_at)}` }
    case 'logging_in':
      return { tone: 'info', word: 'Logging in', since: `since ${fmtClock(c.since)}` }
    case 'connected':
      return { tone: 'success', word: 'Logged in', since: `since ${fmtClock(c.since)}` }
    case 'retrying':
      return { tone: 'warning', word: 'Retrying', since: `next try ${fmtClock(c.next_try_at)}` }
    case 'login_refused':
      return { tone: 'destructive', word: 'Login refused', since: `at ${fmtClock(c.at)}` }
    case 'key_in_use_elsewhere':
      return { tone: 'destructive', word: 'Stopped', since: `at ${fmtClock(c.since)}` }
    case 'disconnected':
      return { tone: 'neutral', word: 'Disconnected', since: `at ${fmtClock(c.at)}` }
  }
}

/** The Stream card's Status. */
export function streamBadge(s: StreamView): Badge & { since?: string } {
  switch (s.state) {
    case 'off':
      return { tone: 'neutral', word: 'Off' }
    case 'connecting':
      return { tone: 'info', word: 'Connecting', since: `since ${fmtClock(s.since)}` }
    case 'connected':
      return { tone: 'success', word: 'Connected', since: `since ${fmtClock(s.since)}` }
    case 'reconnecting':
      return { tone: 'warning', word: 'Reconnecting', since: `since ${fmtClock(s.since)}` }
  }
}

/** Today's instrument list card's Status. */
export function listBadge(l: ListView): Badge & { note?: string } {
  switch (l.state) {
    case 'not_needed':
      return { tone: 'neutral', word: 'Not needed', note: 'no trading today' }
    case 'waiting':
      return { tone: 'neutral', word: 'Waiting', note: l.from ? `downloaded from ${fmtClock(l.from)}` : 'downloaded once Market Data is connected' }
    case 'downloading':
      return { tone: 'info', word: 'Downloading', note: l.tries > 1 ? `try ${l.tries}` : `since ${fmtClock(l.since)}` }
    case 'in_use':
      return { tone: 'success', word: 'In use', note: `downloaded ${fmtClock(l.downloaded_at)}` }
    case 'failing':
      return { tone: 'destructive', word: 'Missing', note: 'retrying every 2 minutes' }
  }
}

/** A picked instrument's readiness (rule I3). */
export function readinessBadge(r: Readiness): Badge & { why?: string } {
  switch (r.state) {
    case 'ready':
      return { tone: 'success', word: 'Ready' }
    case 'not_tradable':
      return { tone: 'destructive', word: 'Not tradable', why: r.reasons.join(' ') }
    case 'waiting':
      return { tone: 'warning', word: 'Waiting', why: r.reason }
    case 'not_streaming':
      return { tone: 'warning', word: 'Not streaming', why: r.reason }
  }
}

/** The Instruments table's Status column; null for an instrument not picked and tradable ("Not picked"). */
export function rowStatusBadge(s: RowStatus): (Badge & { why?: string }) | null {
  if (s.state === 'not_picked') return null
  if (s.state === 'not_tradable') return { tone: 'destructive', word: 'Not tradable', why: s.reasons.join(' ') }
  return readinessBadge(s.readiness)
}

const LOG_TITLE: Record<string, string> = {
  'market_data.logged_in': 'Logged in',
  'market_data.logged_out': 'Logged out',
  'market_data.login_failed': 'Login failed',
  'market_data.session_ended': 'Session ended',
  'market_data.stopped_logging_in': 'Stopped logging in',
  'market_data.index_list': 'Index list downloaded',
  'market_data.stream_connected': 'Stream connected',
  'market_data.stream_lost': 'Stream lost',
  'market_data.reconnect_failed': 'Reconnect failed',
  'market_data.stream_warning': 'Stream warning',
  'market_data.subscribed': 'Subscribed',
  'market_data.subscribe_failed': 'Subscription refused',
  'instrument_list.downloaded': 'Instrument list downloaded',
  'instrument_list.rejected': 'Instrument list refused',
  'instrument_list.failed': 'List download failed',
  'instrument.not_tradable': 'Not tradable today',
}

/** The connection log's Event column; an event this version does not know keeps its code. */
export const logTitle = (event: string) => LOG_TITLE[event] ?? event

/** The status bar's latest event for a connection log line: "Market Data logged in, session valid until …". */
export function logLine(row: { event: string; detail: string }): string {
  const title = logTitle(row.event)
  const what = row.event.startsWith('market_data.') ? `Market Data ${title.charAt(0).toLowerCase()}${title.slice(1)}` : title
  return row.detail ? `${what}, ${row.detail}` : what
}

/** What changed since the last list (rule L8), for the changes card's "What changed" column. */
export function changeWhat(row: ChangeRow): string {
  switch (row.change) {
    case 'instrument_added':
      return 'New in the list'
    case 'instrument_gone':
      return 'Gone from the list'
    case 'lot_size':
      return row.from_expiry ? `Lot size from the ${fmtLongDate(row.from_expiry)} expiry` : 'Lot size'
    case 'freeze_quantity':
      return row.from_expiry ? `Freeze quantity from the ${fmtLongDate(row.from_expiry)} expiry` : 'Freeze quantity'
    case 'strike_gap':
      return 'Strike gap'
    case 'expiries_added':
      return `New expiries: ${row.expiries.map(fmtShortDate).join(', ')}`
    case 'expiries_gone':
      return `Expiries gone: ${row.expiries.map(fmtShortDate).join(', ')}`
  }
}

/** The header light's tone for the engine's light level. */
export function lightTone(level: LightLevel): LightTone {
  return level === 'error' ? 'bad' : level
}

/** The light's text without its "Market Data: " lead, as a sentence, for places that already name Market Data. */
export function lightDetail(text: string): string {
  const rest = text.replace(/^Market Data: /, '')
  return rest.charAt(0).toUpperCase() + rest.slice(1)
}

/**
 * The Dashboard's Market Data signal (approved Dashboard preview v2): the connection in a word on the light's tone,
 * the light's words on hover. Price freshness ("Fresh · 11:24:31") joins it with live prices (part 5c).
 */
export function marketDataSignal(md: MarketDataStatus | null): Badge & { detail: string } {
  if (!md) return { tone: 'neutral', word: 'Starting', detail: 'Market Data: starting' }
  const tone: Tone = { off: 'neutral', ok: 'success', warn: 'warning', error: 'destructive' }[md.light.level] as Tone
  const detail = lightDetail(md.light.text)
  const c = md.connection
  if (c.state === 'not_set_up') return { tone: 'neutral', word: 'Not set up', detail: 'Set up in Connections > Market Data' }
  if (c.state === 'connected') {
    if (md.stream.state === 'reconnecting') return { tone, word: 'Reconnecting', detail }
    if (md.light.level === 'error' && md.list.state !== 'in_use') return { tone, word: 'No list today', detail }
    return { tone, word: 'Connected', detail }
  }
  return { tone, word: connectionBadge(c).word, detail }
}
