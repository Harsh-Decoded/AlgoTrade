// What the account at the broker means, in words (brief ALG-6 part 6b, approved preview of Interactive API): the
// session and margin cards, the banners, the order book and positions rows, the session log badges, the Dashboard's
// Interactive API signal and the status bar's line for a read at the broker. Pure, unit-tested.
import type { Tone } from './badges'
import { appLoginBadge, appLoginBanner, appLoginOf, byApp, isAppLoginAhead, loginHow, sentence, type Badge } from './accountWords'
import { fmtHm, fmtInt, fmtLongDate, fmtPrice, fmtShortDate, fmtStrike, fmtTime, istDay } from '@/lib/format'
import type {
  AccountView,
  AccountsStatus,
  BrokerReadEvent,
  BrokerView,
  ContractView,
  Day,
  KeyKind,
  LastCheck,
  Light,
  MarginView,
  OrderRow,
  PositionRow,
} from '@/lib/engine/types'

const WEEKDAYS = ['Sun', 'Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat']

/** An amount in rupees from the broker's decimal text: "574999.50" → "₹5,74,999.50", "-1250" → "−₹1,250.00". */
export function rupees(value: string | null | undefined): string {
  const text = fmtPrice(value)
  if (text === '—') return text
  return text.startsWith('−') ? `−₹${text.slice(1)}` : `₹${text}`
}

/** A signed amount (MTM): "+848.25", "−429.00", "0.00", with its direction for the colour (standard 17.19). */
export function signedAmount(value: string | null | undefined): { text: string; direction: 'up' | 'down' | null } {
  const text = fmtPrice(value)
  if (text === '—') return { text, direction: null }
  if (text.startsWith('−')) return { text, direction: 'down' }
  if (/^[0,.]+$/.test(text)) return { text, direction: null }
  return { text: `+${text}`, direction: 'up' }
}

/** An option from the day's list as traders write it: "NIFTY 22 Dec 2026 24300 PE". */
export const contractName = (c: ContractView) => `${c.instrument} ${fmtLongDate(c.expiry)} ${fmtStrike(c.strike)} ${c.option}`

/**
 * The instrument of an order or position: the contract named from the day's list, else the broker's trading symbol,
 * else its segment and id (`known` false: the day's list does not hold it).
 */
export function instrumentWords(row: Pick<PositionRow, 'contract' | 'segment' | 'instrument_id'> & { symbol?: string | null }): {
  name: string
  known: boolean
} {
  if (row.contract) return { name: contractName(row.contract), known: true }
  if (row.symbol) return { name: row.symbol, known: true }
  return { name: `${row.segment} ${row.instrument_id}`, known: false }
}

/** Units with their lots (addendum F.5): "65" and "1 lot"; lots only when the lot size divides the units. */
export function quantityWords(units: number, lotSize: number | null | undefined, signed = false): { units: string; lots: string | null } {
  const size = Math.abs(units)
  const sign = signed && units > 0 ? '+' : units < 0 ? '−' : ''
  const text = `${sign}${fmtInt(size)}`
  if (!lotSize || size === 0 || size % lotSize !== 0) return { units: text, lots: null }
  const lots = size / lotSize
  return { units: text, lots: `${fmtInt(lots)} lot${lots === 1 ? '' : 's'}` }
}

export const sideWord = (side: OrderRow['side']) => (side === 'buy' ? 'Buy' : side === 'sell' ? 'Sell' : '—')

/** The order type with its prices: "Market", "Limit 118.00", "Stop limit 118.00, trigger 117.50". */
export function orderTypeWords(row: Pick<OrderRow, 'order_type' | 'price' | 'stop_price'>): string {
  switch (row.order_type) {
    case 'Market':
      return 'Market'
    case 'Limit':
      return row.price ? `Limit ${fmtPrice(row.price)}` : 'Limit'
    case 'StopLimit':
      return `Stop limit ${fmtPrice(row.price)}, trigger ${fmtPrice(row.stop_price)}`
    case 'StopMarket':
      return `Stop market, trigger ${fmtPrice(row.stop_price)}`
    default:
      return row.order_type || '—'
  }
}

/** "PartiallyFilled" → "Partially filled": the broker's status words, as a sentence. */
const statusText = (status: string) => sentence(status.replace(/([a-z])([A-Z])/g, '$1 $2').toLowerCase())

/** An order's status on its tone: filled green, cancelled grey, rejected red, anything still working amber. */
export function orderStatusBadge(status: string): Badge {
  switch (status) {
    case 'Filled':
      return { tone: 'success', word: 'Filled' }
    case 'Cancelled':
      return { tone: 'neutral', word: 'Cancelled' }
    case 'Rejected':
      return { tone: 'destructive', word: 'Rejected' }
    default:
      return { tone: 'warning', word: status ? statusText(status) : 'Unknown' }
  }
}

export const keyWords = (kind: KeyKind) => (kind === 'dealer' ? '(dealer key)' : '(investor key)')

/** "today at 08:52:14", or "Mon 14 Dec at 16:20:03" for another day. */
function atWords(at: string, today: Day): string {
  const day = istDay(at)
  return day === today ? `today at ${fmtTime(at)}` : `${fmtShortDate(day)} at ${fmtTime(at)}`
}

/** The session card's Status: a badge and a note next to it (rules B4-B6). */
export function sessionStatus(account: AccountView, today: Day, marketOpen: boolean): Badge & { note?: string } {
  const app = appLoginBadge(account, today, marketOpen, atWords)
  if (app) return app
  const s = account.state
  switch (s.state) {
    case 'logged_in':
      return { tone: 'success', word: 'Logged in', note: account.logged_in_at ? `${atWords(account.logged_in_at, today)}${byApp(account)}` : undefined }
    case 'log_in_needed':
      return { tone: 'warning', word: 'Log in needed', note: `for ${fmtShortDate(today)}` }
    case 'ended':
      return { tone: 'destructive', word: 'Ended by the broker', note: `at ${fmtTime(s.at)}` }
    case 'no_login_needed':
      return { tone: 'neutral', word: 'No login needed', note: `next login ${fmtShortDate(s.next_trading_day)}` }
    case 'keys_unavailable':
      return { tone: 'destructive', word: 'Keys unavailable' }
    case 'unlinked':
      return { tone: 'neutral', word: 'Unlinked' }
  }
}

/** The session card's Session line. */
export function sessionText(account: AccountView): string {
  const s = account.state
  if (appLoginOf(account)?.state === 'logged_out') return 'none'
  switch (s.state) {
    case 'logged_in':
      return 'for today only; the broker ends it before the next trading day'
    case 'log_in_needed':
      return account.last_login_day ? `${fmtShortDate(account.last_login_day)}’s session has ended` : 'none yet'
    case 'ended':
    case 'unlinked':
      return 'none'
    case 'no_login_needed':
      return 'none needed: no trading today'
    case 'keys_unavailable':
      return `${sentence(s.problem)}. Type the key and secret again in Client accounts.`
  }
}

/** The session card's Last check: the time (shown in figures) and the words after it. */
export function lastCheckWords(check: LastCheck | null): { time: string | null; words: string; tone?: 'warn' | 'bad' } {
  if (!check) return { time: null, words: 'not yet' }
  const time = fmtTime(check.at)
  switch (check.result) {
    case 'valid':
      return { time, words: 'IST, every minute in market hours' }
    case 'no_session':
      return { time, words: 'IST: no valid session' }
    case 'ended':
      return { time, words: 'IST: the broker refused the session', tone: 'bad' }
    case 'failed':
      return { time, words: `IST: ${check.reason}; the session is kept and checked again in a minute`, tone: 'warn' }
  }
}

/** "11:01:55" today, else "Mon 14 Dec, 15:44:58". */
function readWhen(at: string, today: Day): string {
  const day = istDay(at)
  return day === today ? fmtTime(at) : `${fmtShortDate(day)}, ${fmtTime(at)}`
}

/** The logged-out margin card's line: the last value read, which no check uses. */
export function lastMarginWords(margin: MarginView | null, today: Day): string {
  if (!margin) return 'No margin has been read for this account yet.'
  return `Last read ${readWhen(margin.read_at, today)} IST: ${rupees(margin.available)} available. That value is not used for any check.`
}

export type Banner = { tone: 'warning' | 'destructive'; title: string; text: string; action: 'log_in' | 'try_now' }

/** "the margin from 11:24:25 and the orders and positions from 11:24:30": what the stale banner still shows. */
function shownFrom(view: BrokerView): string {
  const parts: string[] = []
  if (view.margin) parts.push(`the margin from ${fmtTime(view.margin.read_at)}`)
  const orders = view.orders?.read_at
  const positions = view.positions?.read_at
  if (orders && positions && fmtTime(orders) === fmtTime(positions)) parts.push(`the orders and positions from ${fmtTime(orders)}`)
  else {
    if (orders) parts.push(`the orders from ${fmtTime(orders)}`)
    if (positions) parts.push(`the positions from ${fmtTime(positions)}`)
  }
  if (!parts.length) return 'Nothing has been read yet.'
  const last = parts.pop()
  return `Showing ${parts.length ? `${parts.join(', ')} and ${last}` : last}.`
}

/**
 * The banner over the Interactive API page (approved preview, states Log in needed, Session ended, Refresh failed):
 * an account without today's session, a session the broker ended, or a refresh that failed while the session holds.
 * An account the app logs in by itself has the banner of Client accounts (brief ALG-25).
 */
export function interactiveBanner(account: AccountView, view: BrokerView | undefined, light: Light, today: Day): Banner | null {
  const name = account.name
  const open = light.level === 'error'
  const app = appLoginBanner(account, today, open, ' on Client accounts')
  if (app !== undefined) return app && { ...app, action: 'log_in' }
  const s = account.state
  const how = loginHow(account.login_method, false)
  if (s.state === 'log_in_needed')
    return open
      ? {
          tone: 'destructive',
          title: `${name} is not logged in and the market is open.`,
          text: `Nothing can trade on ${name} until you log in ${how}.`,
          action: 'log_in',
        }
      : {
          tone: 'warning',
          title: 'Log in needed for today: the broker ends every API session before the next trading day.',
          text: `The market opens at 09:15 IST. Nothing can trade on ${name} until you log in ${how}. Reminders at 08:45 and 09:05; at 09:15 the Broker light turns red.`,
          action: 'log_in',
        }
  if (s.state === 'ended')
    return {
      tone: open ? 'destructive' : 'warning',
      title: `The broker ended ${name}’s session at ${fmtTime(s.at)} IST.`,
      text: `Possible causes: this key logged in somewhere else (one session per key), or a logout elsewhere. ${
        open ? `The market is open and nothing can trade on ${name}` : `Nothing can trade on ${name}`
      } until you log in again ${how}.`,
      action: 'log_in',
    }
  const failed = view?.refresh_failed
  if (s.state === 'logged_in' && failed) {
    const check = view.last_check
    const session =
      check?.result === 'valid'
        ? ` The session itself is still valid (last check ${fmtTime(check.at)}).`
        : check?.result === 'failed'
          ? ` The session check at ${fmtTime(check.at)} failed too; the session is kept and checked again in a minute.`
          : ''
    return {
      tone: 'warning',
      title: `Could not refresh at ${fmtTime(failed.at)} IST: ${failed.reason}.`,
      text: `${shownFrom(view)} Next try at ${fmtTime(failed.next_try_at)}.${session}`,
      action: 'try_now',
    }
  }
  return null
}

/** The session log's badge for each event (rule C6). */
export function logBadge(event: string, detail: string): Badge {
  switch (event) {
    case 'broker_login.started':
      return { tone: 'neutral', word: 'Login started' }
    case 'broker_login.page_opened':
      return { tone: 'neutral', word: 'Login window opened' }
    case 'broker_login.dealer_key':
      return { tone: 'neutral', word: 'Pick the client' }
    case 'broker_login.finished':
      return { tone: 'success', word: 'Logged in' }
    case 'broker_login.failed':
      return { tone: 'destructive', word: /^the (broker refused|broker returned|return address had no access token)/.test(detail) ? 'Login refused' : 'Login failed' }
    case 'broker_login.stopped':
      return { tone: 'destructive', word: 'Stopped logging in' }
    case 'broker_login.cancelled':
      return { tone: 'warning', word: 'Login cancelled' }
    case 'broker_login.reminder':
      return { tone: detail.endsWith('the market is open') ? 'destructive' : 'warning', word: 'Reminder' }
    case 'broker_session.restored':
      return { tone: 'neutral', word: 'Session restored' }
    case 'broker_session.check_failed':
      return { tone: 'warning', word: 'Check failed' }
    case 'broker_session.ended':
      return { tone: 'destructive', word: 'Session ended' }
    case 'broker_session.expired':
      return { tone: 'neutral', word: 'Session check' }
    case 'broker_session.logged_out':
      return { tone: 'neutral', word: detail === 'the account was unlinked' ? 'Unlinked' : 'Logged out' }
    case 'broker_session.margin_read':
      return { tone: 'neutral', word: 'Margin read' }
    case 'broker.read_failed':
      return { tone: 'warning', word: 'Refresh failed' }
    case 'client_account.cannot_trade_segment':
      return { tone: 'warning', word: 'Segment missing' }
    case 'client_account.unlinked':
      return { tone: 'neutral', word: 'Unlinked' }
    default:
      return { tone: 'neutral', word: event }
  }
}

const DAY_MS = 86_400_000

/** A session log time: "08:52:14" today, "Mon 15:44:58" within the week, else "7 Dec 15:44:58". */
export function logTime(at: string, today: Day): string {
  const day = istDay(at)
  if (!day || day === today) return fmtTime(at)
  const days = (Date.parse(`${today}T00:00:00Z`) - Date.parse(`${day}T00:00:00Z`)) / DAY_MS
  const weekday = WEEKDAYS[new Date(`${day}T00:00:00Z`).getUTCDay()]
  if (days > 0 && days < 7) return `${weekday} ${fmtTime(at)}`
  return `${fmtLongDate(day).replace(/ \d{4}$/, '')} ${fmtTime(at)}`
}

/** The linked accounts (the Dashboard's signal counts these). */
const linked = (accounts: AccountView[]) => accounts.filter((a) => a.state.state !== 'unlinked')

/** "CLIENT-04" or "CLIENT-04, CLIENT-07", else "3 accounts". */
const names = (accounts: AccountView[]) => (accounts.length <= 2 ? accounts.map((a) => a.name).join(', ') : `${accounts.length} accounts`)

/** One account's line in the signal's detail. */
function accountLine(account: AccountView, marketOpen: boolean, today: Day): string {
  const app = appAccountLine(account, today)
  if (app) return app
  const s = account.state
  switch (s.state) {
    case 'logged_in':
      return `${account.name}: logged in at ${fmtTime(account.logged_in_at)} IST${byApp(account)}`
    case 'log_in_needed':
      return marketOpen ? `${account.name}: nothing can trade until you log in` : `${account.name}: log in before 09:15 IST`
    case 'ended':
      return `${account.name}: the broker ended the session at ${fmtTime(s.at)} IST; nothing can trade until you log in`
    case 'no_login_needed':
      return `${account.name}: no trading today; next login ${fmtShortDate(s.next_trading_day)}`
    case 'keys_unavailable':
      return `${account.name}: the key and secret cannot be read; type them again in Client accounts`
    case 'unlinked':
      return `${account.name}: unlinked`
  }
}

/** The line of an account the app logs in by itself, while it has no session (brief ALG-25); null when the state's own
 *  line fits. */
function appAccountLine(account: AccountView, today: Day): string | null {
  const app = appLoginOf(account)
  switch (app?.state) {
    case 'scheduled':
      return isAppLoginAhead(account) ? `${account.name}: ${loginDue(app.next_at, today)} IST` : null
    case 'trying':
      return `${account.name}: trying to log in${app.next_try_at ? `, next try ${fmtTime(app.next_try_at)} IST` : ''}`
    case 'refused':
      return `${account.name}: login refused at ${fmtTime(app.at)} IST; nothing can trade until a login works`
    case 'logged_out':
      return `${account.name}: you logged out at ${fmtTime(app.at)} IST; nothing can trade until the next login`
    default:
      return null
  }
}

/** "logs in at 08:25", after the close "logs in on Mon 4 Jan at 08:25": the app's next login, which is ahead. */
const loginDue = (at: string, today: Day) => `logs in ${istDay(at) === today ? '' : `on ${fmtShortDate(istDay(at))} `}at ${fmtHm(at)}`

/** The amber signal while accounts lack a session: the app logs them in at 08:25, is trying to, or needs you. */
function lackingWord(lacking: AccountView[], today: Day): string {
  const yours = lacking.filter((a) => !isAppLoginAhead(a) && appLoginOf(a)?.state !== 'trying')
  if (yours.length) return `Log in needed · ${names(yours)}`
  const trying = lacking.filter((a) => appLoginOf(a)?.state === 'trying')
  if (trying.length) return `Trying to log in · ${names(trying)}`
  const app = lacking[0] && appLoginOf(lacking[0])
  return app ? sentence(loginDue(app.next_at, today)) : 'Log in needed'
}

/** The Dashboard's Interactive API signal (approved preview, state Dashboard signal): words, tone and a line per account. */
export function interactiveSignal(status: AccountsStatus | null | undefined, today: Day): Badge & { detail: string } {
  if (!status) return { tone: 'neutral', word: 'Starting', detail: 'Client accounts: starting' }
  const accounts = linked(status.accounts)
  if (!accounts.length) return { tone: 'neutral', word: 'Not set up', detail: 'Add a client account in Connections' }
  const level = status.light.level
  const detail = accounts.map((a) => accountLine(a, level === 'error', today)).join('; ')
  const lacking = accounts.filter((a) => ['log_in_needed', 'ended', 'keys_unavailable'].includes(a.state.state))
  const tone: Tone = { off: 'neutral', ok: 'success', warn: 'warning', error: 'destructive' }[level] as Tone
  if (level === 'error') return { tone, word: `No session · ${names(lacking)}`, detail }
  if (level === 'warn') {
    if (lacking.length) return { tone, word: lackingWord(lacking, today), detail }
    if (status.login) return { tone, word: `Logging in · ${status.login.account_name}`, detail }
    return { tone, word: 'Check accounts', detail }
  }
  if (level === 'ok') {
    const n = accounts.filter((a) => a.state.state === 'logged_in').length
    return { tone, word: `Logged in · ${n} account${n === 1 ? '' : 's'}`, detail }
  }
  return { tone, word: 'No trading today', detail }
}

/** The status bar's line for a read at the broker: a margin read, or a read that failed and its next try. */
export function brokerReadLine(read: BrokerReadEvent): { text: string; tone?: 'warn' } {
  if (read.failed !== null)
    return { text: `${read.account_name} refresh failed${read.next_try_at ? `, next try ${fmtTime(read.next_try_at)}` : ''}`, tone: 'warn' }
  return { text: `${read.account_name} margin read, ${rupees(read.margin_available)} available` }
}
