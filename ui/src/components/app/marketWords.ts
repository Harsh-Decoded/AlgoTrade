// What the Market Data service's states mean, in words (briefs ALG-5 5b and 5c, and ALG-15; approved previews): the
// connection, stream and list badges, a picked instrument's readiness and subscription requests, the connection log's
// event names, the changes since the last list, the header's Data light and tickers, the Dashboard's Market Data signal,
// and the price cards' freshness, clock and strike words. Pure, unit-tested.
import type { LightTone } from './lights'
import type { Tone } from './badges'
import { fmtClock, fmtHm, fmtInt, fmtLongDate, fmtPrice, fmtShortDate, fmtStrike, fmtTime, istDay, toMs } from '@/lib/format'
import type {
  ChangeRow,
  CheckReport,
  ClockView,
  Connection,
  ExpiryWindow,
  FeedView,
  LightLevel,
  ListView,
  MarketDataStatus,
  MdCheckState,
  Readiness,
  RequestsView,
  RowStatus,
  SpotRow,
  SpotState,
  StreamView,
  StrikeRowView,
  TickersView,
} from '@/lib/engine/types'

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
      return { tone: 'destructive', word: 'Not tradable', why: r.reasons.join('; ') }
    case 'waiting':
    case 'subscribing':
      return { tone: 'warning', word: 'Waiting', why: r.reason }
    case 'not_streaming':
      return { tone: 'warning', word: 'Not streaming', why: r.reason }
  }
}

/**
 * Under a picked instrument whose strikes are subscribing (rule P5; approved preview): when the next request goes and
 * the broker's limits that make it wait, or why the last request goes again and when.
 */
export function subscribingNote(name: string, requests: RequestsView | null): string {
  const rule = `No strike of ${name} is chosen until all of them stream.`
  if (!requests) return rule
  const at = fmtClock(requests.next_at)
  if (requests.problem) {
    const what = requests.problem.refused ? 'The server refused the last request' : 'The last request failed'
    return `${what}: ${requests.problem.reason}. It is sent again at ${at}. ${rule}`
  }
  return `The next request goes at ${at}. Your broker’s server takes up to ${fmtInt(requests.per_request)} instruments per request, sent ${requests.seconds_apart} s apart. ${rule}`
}

/** The Instruments table's Status column; null for an instrument not picked and tradable ("Not picked"). */
export function rowStatusBadge(s: RowStatus): (Badge & { why?: string }) | null {
  if (s.state === 'not_picked') return null
  if (s.state === 'not_tradable') return { tone: 'destructive', word: 'Not tradable', why: s.reasons.join('; ') }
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
  'instrument_list.missing': 'No list by 09:15',
  'market_data.window_moved': 'Window moved',
  'market_data.market_open': 'Market open',
  'market_data.spot_ended': 'Spot ended',
  'market_data.market_closed': 'Market closed',
  'market_data.prices_stale': 'Prices stale',
  'market_data.prices_fresh': 'Prices fresh',
  'market_data.prices_not_moving': 'Prices not moving',
  'market_data.clock_behind': 'PC clock behind',
}

/** The connection log's Event column; an event this version does not know keeps its code. */
export const logTitle = (event: string) => LOG_TITLE[event] ?? event

/** A title inside a sentence: "Logged in" reads "logged in"; a word in capitals such as "PC" keeps them. */
const midSentence = (title: string) => (/^[A-Z]{2}/.test(title) ? title : `${title.charAt(0).toLowerCase()}${title.slice(1)}`)

/** The status bar's latest event for a connection log line: "Market Data logged in, session valid until …". */
export function logLine(row: { event: string; detail: string }): string {
  const title = logTitle(row.event)
  const what = row.event.startsWith('market_data.') ? `Market Data ${midSentence(title)}` : title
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
 * the light's words on hover; with fresh prices, "Fresh · 11:24:31" (the newest spot update, from the tickers).
 */
export function marketDataSignal(md: MarketDataStatus | null, newestUpdate: string | null = null): Badge & { detail: string } {
  if (!md) return { tone: 'neutral', word: 'Starting', detail: 'Market Data: starting' }
  const tone: Tone = { off: 'neutral', ok: 'success', warn: 'warning', error: 'destructive' }[md.light.level] as Tone
  const detail = lightDetail(md.light.text)
  const c = md.connection
  if (c.state === 'not_set_up') return { tone: 'neutral', word: 'Not set up', detail: 'Set up in Connections > Market Data' }
  if (c.state === 'connected') {
    if (md.stream.state === 'reconnecting') return { tone, word: 'Reconnecting', detail }
    if (md.light.level === 'error' && md.list.state !== 'in_use') return { tone, word: 'No list today', detail }
    switch (md.prices.state) {
      case 'spot_ended':
        return { tone, word: 'Connected', detail }
      case 'fresh':
        return { tone, word: newestUpdate ? `Fresh · ${fmtTime(newestUpdate)}` : 'Fresh', detail }
      case 'stale':
        return { tone, word: 'Stale', detail }
      case 'not_moving':
        return { tone, word: 'Not moving', detail }
      case 'clock_behind':
        return { tone, word: 'Check the PC clock', detail }
      case 'opening':
        return { tone, word: 'Opening', detail }
    }
    return { tone, word: 'Connected', detail }
  }
  return { tone, word: connectionBadge(c).word, detail }
}

/** A spot's freshness badge (approved Spot prices card): Fresh, "41 s old", Stale, "Ended 15:30", Close. */
export function spotBadge(s: SpotState): Badge {
  switch (s.state) {
    case 'fresh':
      return { tone: 'success', word: 'Fresh' }
    case 'aging':
      return { tone: 'warning', word: `${s.seconds} s old` }
    case 'stale':
      return { tone: 'destructive', word: 'Stale' }
    case 'ended':
      return { tone: 'neutral', word: 'Ended 15:30' }
    case 'closed':
      return { tone: 'neutral', word: 'Close' }
    case 'opening':
      return { tone: 'info', word: 'Waiting for the open' }
    case 'ahead_of_clock':
      return { tone: 'destructive', word: 'Check the PC clock' }
    case 'no_price':
      return { tone: 'neutral', word: 'No price' }
  }
}

/** The header tickers' note after the prices, and the words on hover (approved preview: "stale since 10:41:07"). */
export function tickerNote(t: TickersView | undefined): { note?: string; title: string } {
  const rows = t?.tickers ?? []
  if (rows.every((r) => r.price === null)) return { title: 'Prices start once Market Data has connected' }
  if (!t?.market_open) return { note: 'Close', title: 'Market closed: closing prices' }
  if (rows.some((r) => r.state.state === 'ended')) return { note: 'ended 15:30', title: 'Spot ended at 15:30 IST; options trade until 15:45 IST' }
  const newest = newestUpdate(rows)
  if (rows.some((r) => r.state.state === 'stale'))
    return { note: newest ? `stale since ${fmtTime(newest)}` : 'stale', title: newest ? `Prices stopped updating at ${fmtTime(newest)} IST` : 'Prices are stale' }
  const aging = rows.map((r) => (r.state.state === 'aging' ? r.state.seconds : 0)).reduce((a, b) => Math.max(a, b), 0)
  if (aging > 0 && newest) return { note: `${aging} s ago`, title: `No updates since ${fmtTime(newest)} IST` }
  if (rows.some((r) => r.state.state === 'ahead_of_clock')) return { note: 'check the PC clock', title: 'Price times are ahead of the PC clock' }
  return { title: newest ? `Spot prices from Market Data, updated ${fmtTime(newest)} IST` : 'Spot prices from Market Data' }
}

/** The newest exchange update of some spots. */
export function newestUpdate(rows: SpotRow[]): string | null {
  return rows.reduce<string | null>((newest, r) => (r.updated_at && (!newest || toMs(r.updated_at) > toMs(newest)) ? r.updated_at : newest), null)
}

/** The Stream card's PC clock (rule P7). */
export function clockWords(c: ClockView, marketOpen: boolean): { text: string; tone?: Tone } {
  switch (c.state) {
    case 'within':
      return { text: 'within 1 s of the exchange' }
    case 'behind':
      return c.too_far ? { text: `${c.seconds} s behind the exchange: check the PC clock`, tone: 'destructive' } : { text: `${c.seconds} s behind the exchange`, tone: 'warning' }
    case 'late':
      return { text: `updates arrive ${c.seconds} s late`, tone: 'warning' }
    case 'not_checked':
      return { text: marketOpen ? 'not checked: no update in the last 10 s' : 'not checked while the market is closed' }
  }
}

/** The Stream card's Updates (rule H3): the count, shown as a figure, and the words after it. */
export function updatesWords(feed: FeedView, marketOpen: boolean, streaming: boolean): { count: string | null; text: string } {
  if (feed.updates_last_minute > 0) return { count: fmtInt(feed.updates_last_minute), text: ` in the last minute${feed.spot_only ? ' (spot only)' : ''}` }
  if (!streaming) return { count: null, text: 'none since the stream stopped' }
  return { count: null, text: marketOpen ? 'none in the last minute' : 'none since the close' }
}

export type Direction = 'up' | 'down' | 'flat'

/** Which way a signed decimal written as text points. */
function directionOf(value: string): Direction {
  if (value.startsWith('-')) return 'down'
  return /^[0.]+$/.test(value) ? 'flat' : 'up'
}

/** A signed percentage with its sign in front (addendum F.5, standard 17.19): "+0.42%", "−0.31%", "0.00%". */
export function signedPercent(percent: string): string {
  const d = directionOf(percent)
  return `${d === 'up' ? '+' : ''}${fmtPrice(percent)}%`
}

/** A spot's change since the previous close (approved Spot prices card): "+101.40 (+0.42%)", coloured by its direction. */
export function signedChange(change: string | null, percent: string | null): { text: string; direction: Direction } | null {
  if (change === null) return null
  const direction = directionOf(change)
  const amount = `${direction === 'up' ? '+' : ''}${fmtPrice(change)}`
  return { text: percent === null ? amount : `${amount} (${signedPercent(percent)})`, direction }
}

/**
 * The option window's note while the market is closed (approved preview: "Market closed: these are the day’s last
 * trades. The rules choose nothing until 09:15 IST tomorrow."), said right before the open and after a holiday too.
 */
export function closedNote(at: string, nextOpen: string | null, newestTrade: string | null): string {
  const today = istDay(at) ?? ''
  const openDay = nextOpen ? istDay(nextOpen) : null
  const opensToday = openDay === today
  const tradeDay = newestTrade ? istDay(newestTrade) : null
  // Before the open, today's trades can only be early ones (spot values in the pre-open), not the day's last.
  const trades = !tradeDay
    ? 'no trades yet'
    : tradeDay !== today
      ? `these are the last trades of ${fmtShortDate(tradeDay)}`
      : opensToday
        ? 'these are the latest trades'
        : 'these are the day’s last trades'
  const until = !nextOpen || !openDay
    ? 'until the market opens'
    : opensToday
      ? `until ${fmtHm(nextOpen)} IST`
      : isNextDay(today, openDay)
        ? `until ${fmtHm(nextOpen)} IST tomorrow`
        : `until ${fmtHm(nextOpen)} IST on ${fmtShortDate(openDay)}`
  return `${opensToday ? 'Market not open yet' : 'Market closed'}: ${trades}. The rules choose nothing ${until}.`
}

/** The option window's note while the stream is down in market hours (approved preview, state Reconnecting). */
export function reconnectNote(lastTick: string | null): string {
  return `${lastTick ? `No updates since ${fmtTime(lastTick)}.` : 'No updates yet.'} These prices turn stale 60 s after their last trade; the strike choice then finds nothing.`
}

/**
 * Why the expiry for new trades has no strike while the market is open (rule P7; approved preview: "No strike: every
 * price is older than 60 s."); null when it has one, or when the expiry chooses nothing (an expiring one).
 */
export function noStrikeNote(expiry: ExpiryWindow, marketOpen: boolean): string | null {
  if (!marketOpen || !expiry.chooses || expiry.chosen !== null || expiry.rows.length === 0) return null
  const counted = expiry.rows.filter((r) => r.verdict !== 'outside_window')
  if (counted.length > 0 && counted.every((r) => r.verdict === 'call_too_old' || r.verdict === 'put_too_old')) return 'every price is older than 60 s.'
  if (counted.some((r) => r.verdict === 'call_ahead_of_clock' || r.verdict === 'put_ahead_of_clock')) return 'price times are ahead of the PC clock; check the PC clock.'
  return 'no strike in the window has a call and a put that both traded in the last 60 s.'
}

/** A Check now result's badge (approved dialog): Pass, Warning, Fail, Not checked. */
export function checkBadge(state: MdCheckState): Badge {
  switch (state) {
    case 'pass':
      return { tone: 'success', word: 'Pass' }
    case 'warning':
      return { tone: 'warning', word: 'Warning' }
    case 'fail':
      return { tone: 'destructive', word: 'Fail' }
    case 'not_checked':
      return { tone: 'neutral', word: 'Not checked' }
  }
}

/** The Check now dialog's line under its title: "Checked at 11:24:33 IST. 6 pass, 1 warning." (counts of none left out). */
export function checkSummary(report: CheckReport): string {
  const count = (state: MdCheckState) => report.checks.filter((c) => c.state === state).length
  const warnings = count('warning')
  const counts = [
    [count('pass'), `${count('pass')} pass`],
    [warnings, `${warnings} ${warnings === 1 ? 'warning' : 'warnings'}`],
    [count('fail'), `${count('fail')} fail`],
    [count('not_checked'), `${count('not_checked')} not checked`],
  ] as const
  const said = counts.filter(([n]) => n > 0).map(([, words]) => words)
  return `Checked at ${fmtClock(report.checked_at)}.${said.length ? ` ${said.join(', ')}.` : ''}`
}

/** How long the checks took, to the next tenth of a second: "Took 0.1 s". */
export function tookWords(ms: number): string {
  return `Took ${(Math.ceil(ms / 100) / 10).toFixed(1)} s`
}

/** A check's detail split at its double asterisks: the parts between them are shown in bold. */
export function boldParts(detail: string): { text: string; bold: boolean }[] {
  return detail
    .split('**')
    .map((text, i) => ({ text, bold: i % 2 === 1 }))
    .filter((p) => p.text !== '')
}

/** A strike row's tag in the option window (approved preview): what the rules make of it now. */
export function strikeTag(row: StrikeRowView, expiry: ExpiryWindow, marketOpen: boolean): (Badge & { dim: boolean }) | null {
  if (!marketOpen) return null
  switch (row.verdict) {
    case 'chosen':
      return expiry.chooses ? { tone: 'success', word: 'Rules would choose', dim: false } : null
    case 'not_smallest':
      return null
    case 'outside_window':
      return { tone: 'neutral', word: 'Outside the 4% window', dim: true }
    case 'call_too_old':
    case 'put_too_old': {
      const callOld = row.verdict === 'call_too_old' || row.call === null
      const putOld = row.verdict === 'put_too_old' || row.put === null
      if (callOld && putOld) return { tone: 'destructive', word: 'Stale', dim: true }
      return { tone: 'neutral', word: putOld ? 'PE: no trade in 60 s' : 'CE: no trade in 60 s', dim: true }
    }
    case 'no_call':
      return { tone: 'neutral', word: 'CE: no trade yet', dim: true }
    case 'no_put':
      return { tone: 'neutral', word: 'PE: no trade yet', dim: true }
    case 'call_ahead_of_clock':
    case 'put_ahead_of_clock':
      return { tone: 'destructive', word: 'Check the PC clock', dim: true }
  }
}

/**
 * The rows shown before Show all: the `count` strikes nearest ATM, as many above as below (approved preview: "Showing 9
 * of 43 strikes, nearest ATM"). The rows come sorted by strike; without an ATM the middle ones are shown.
 */
export function nearestRows<T extends { strike: string }>(rows: T[], atm: string | null, count = 9): T[] {
  if (rows.length <= count) return rows
  const exact = atm === null ? -1 : rows.findIndex((r) => sameStrike(r.strike, atm))
  const above = atm === null ? -1 : rows.findIndex((r) => Number(r.strike) >= Number(atm))
  const centre = exact >= 0 ? exact : above >= 0 ? above : atm === null ? Math.floor(rows.length / 2) : rows.length - 1
  const start = Math.min(Math.max(centre - Math.floor(count / 2), 0), rows.length - count)
  return rows.slice(start, start + count)
}

/** Whether two strikes written as text are the same price ("24250" and "24250.00"). */
const sameStrike = (a: string, b: string) => fmtStrike(a) === fmtStrike(b)

/** An expiry's tab badge (approved preview: "New trades today", "Expiring tomorrow"); `today` is "2026-12-14". */
export function expiryRoleBadge(w: Pick<ExpiryWindow, 'role' | 'expiry'>, today: string): Badge | null {
  switch (w.role) {
    case 'new_trades':
      return { tone: 'success', word: 'New trades today' }
    case 'expiring_today':
      return { tone: 'warning', word: 'Expiring today' }
    case 'expiring_next_trading_day':
      return { tone: 'warning', word: isNextDay(today, w.expiry) ? 'Expiring tomorrow' : `Expiring ${fmtShortDate(w.expiry)}` }
    case null:
      return null
  }
}

/** Whether `day` is the calendar day after `today` (both "2026-12-14"). */
function isNextDay(today: string, day: string): boolean {
  const ms = (d: string) => Date.UTC(Number(d.slice(0, 4)), Number(d.slice(5, 7)) - 1, Number(d.slice(8, 10)))
  return ms(day) - ms(today) === 86_400_000
}
