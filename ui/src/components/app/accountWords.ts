// What the client accounts' states mean, in words (brief ALG-6 part 6a, approved preview of Client accounts): each
// account's login and session columns, the banners of an account that needs its login, the login dialogs, the
// account history and the session log lines of the status bar. Pure, unit-tested. An account logs in with its key and
// secret or on the broker's page (brief ALG-13 W1): the words that say how to log in follow its choice.
import type { Tone } from './badges'
import { fmtClock, fmtShortDate, fmtTime, istDay } from '@/lib/format'
import type { AccountView, AlgoChoice, CancelReason, Day, KeyKind, Light, LoginMethod, LoginStage, Provider, SessionLogRow } from '@/lib/engine/types'

export type Badge = { tone: Tone; word: string }

/** The engine's reason as the start of a sentence. */
export const sentence = (text: string) => text.charAt(0).toUpperCase() + text.slice(1)

export const providerWord = (provider: Provider) => ({ xts: 'XTS' })[provider]

export const keyKindWord = (kind: KeyKind) => (kind === 'dealer' ? 'Dealer' : 'Investor')

/** Interactive API's Live trading row (brief ALG-9 D1): "algo ID 21001 · category 211, sent on every live order". */
export function algoWords(algo: AlgoChoice): { words: string; set: boolean } {
  switch (algo.choice) {
    case 'set':
      return { words: `algo ID ${algo.id}${algo.category ? ` · category ${algo.category}` : ''}, sent on every live order`, set: true }
    case 'not_needed':
      return { words: 'no algo ID: your broker needs none for these orders', set: true }
    case 'not_set':
      return { words: 'algo ID not set: no run goes live on this account until it is (Client accounts)', set: false }
  }
}

/** "08:52:14" today, else "Fri 11 Dec 16:20:03". */
function whenWords(at: string, today: Day): string {
  const day = istDay(at)
  return day === today ? `today ${fmtTime(at)}` : `${fmtShortDate(day)} ${fmtTime(at)}`
}

/** The accounts table's Login column: a badge and a note next to it (rules B4-B6, A9). */
export function loginBadge(account: AccountView, today: Day): Badge & { note?: string } {
  const s = account.state
  switch (s.state) {
    case 'logged_in':
      return { tone: 'success', word: 'Logged in', note: account.logged_in_at ? whenWords(account.logged_in_at, today) : undefined }
    case 'log_in_needed':
      return { tone: 'warning', word: 'Log in needed', note: `for ${fmtShortDate(today)}` }
    case 'ended':
      return { tone: 'destructive', word: 'Session ended', note: `at ${fmtTime(s.at)}` }
    case 'no_login_needed':
      return { tone: 'neutral', word: 'No login needed', note: `next login ${fmtShortDate(s.next_trading_day)}` }
    case 'keys_unavailable':
      return { tone: 'destructive', word: 'Keys unavailable' }
    case 'unlinked':
      return { tone: 'neutral', word: 'Unlinked', note: account.unlinked_at ? `since ${fmtShortDate(istDay(account.unlinked_at))}` : undefined }
  }
}

/** The accounts table's Session column. */
export function sessionWords(account: AccountView, today: Day): string {
  const s = account.state
  const ended = account.last_login_day ? `${fmtShortDate(account.last_login_day)}’s session has ended` : 'No session yet'
  switch (s.state) {
    case 'logged_in': {
      const day = account.logged_in_at ? istDay(account.logged_in_at) : null
      return day === today ? `for today, ${fmtShortDate(day)}` : `for ${fmtShortDate(day)}`
    }
    case 'log_in_needed':
      return ended
    case 'ended':
      return `The broker ended it at ${fmtClock(s.at)}`
    case 'no_login_needed':
      return 'No trading today'
    case 'keys_unavailable':
      return `${sentence(s.problem)}. Type the key and secret again in Edit.`
    case 'unlinked':
      return '—'
  }
}

/** Which button an account's row offers first. */
export type RowAction = 'log_in' | 'link_again' | 'edit' | 'open' | null

export function rowAction(account: AccountView): RowAction {
  switch (account.state.state) {
    case 'logged_in':
      return 'open'
    case 'log_in_needed':
    case 'ended':
      return 'log_in'
    case 'keys_unavailable':
      return 'edit'
    case 'unlinked':
      return 'link_again'
    case 'no_login_needed':
      return null
  }
}

/** How an account's login is made, to end "until you log in …" (brief ALG-13 W1): with the saved key and secret, or
 *  with the password and TOTP typed on the broker's page (`onPage` names the page). */
export function loginHow(method: LoginMethod, onPage = true): string {
  if (method === 'key_and_secret') return 'with its key and secret'
  return onPage ? 'on the broker’s page with your password and TOTP' : 'with your password and TOTP'
}

/** A banner over the list for an account that needs its login (rules B5, B6): title, text and its tone. */
export function accountBanner(account: AccountView, light: Light): { tone: 'warning' | 'destructive'; title: string; text: string } | null {
  const name = account.name
  const s = account.state
  if (s.state === 'log_in_needed') {
    const how = loginHow(account.login_method)
    if (light.level === 'error')
      return {
        tone: 'destructive',
        title: `${name} is not logged in and the market is open.`,
        text: `Nothing can trade on ${name} until you log in ${how}.`,
      }
    return {
      tone: 'warning',
      title: `${name} needs today’s login: the broker ends every API session before the next trading day.`,
      text: `The market opens at 09:15 IST. Nothing can trade on ${name} until you log in ${how}. Reminders at 08:45 and 09:05; at 09:15 the Broker light turns red.`,
    }
  }
  if (s.state === 'ended')
    return {
      tone: light.level === 'error' ? 'destructive' : 'warning',
      title: `The broker ended ${name}’s session at ${fmtClock(s.at)}.`,
      text: `${sentence(s.reason)}. It can happen at the broker’s daily end of sessions, when your key logs in somewhere else, or after a logout elsewhere. Log in again to trade on ${name}.`,
    }
  return null
}

/** "xts.example.com" from the login's page "xts.example.com/interactive": the server the login window should show. */
export const pageServer = (pageHost: string) => pageHost.split('/')[0] ?? pageHost

/** The waiting dialog's heading and line for each stage of the login; `product` is the app's name (brand file). */
export function stageWords(stage: LoginStage, product: string): { title: string; text: string } {
  switch (stage.stage) {
    case 'logging_in':
      return {
        title: 'Logging in with the key and secret',
        text: `${product} is asking your broker’s server, ${stage.server}, for today’s API session. No login page, nothing to type at the broker.`,
      }
    case 'waiting':
      return {
        title: 'Waiting for your login on the broker’s page',
        text: `Type your user ID, password and TOTP in the login window. When the broker returns, ${product} takes the access token, closes the window and finishes the login.`,
      }
    case 'finishing':
      return { title: 'Finishing the login', text: `The broker returned the access token. ${product} is opening the API session.` }
    case 'pick_client':
      return { title: 'Pick the client', text: 'The login worked with a dealer key.' }
  }
}

/** The dealer key's client choice (brief ALG-13 W10): words that fit a key with one client as well as several. */
export const pickClientWords = (name: string) => `The login worked with a dealer key. Pick the client ${name} trades for: every read, and every live order, names it.`

/** Why a login was cancelled, for the dialog it was started from. */
export function cancelledWords(reason: CancelReason): string {
  switch (reason) {
    case 'window_closed':
      return 'The login window was closed before the broker returned. Nothing was kept. Press Log in to try again.'
    case 'you_cancelled':
      return 'Nothing was kept. Press Log in to try again.'
    case 'timed_out':
      return 'The login was not finished within 10 minutes. Nothing was kept. Press Log in to try again.'
    case 'window_failed':
      return 'The login window could not be opened. Nothing was kept.'
  }
}

/** The finished login's segments, the traded F&O ones first: "NSE F&O, BSE F&O, NSE cash, BSE cash". */
export function segmentsText(segments: string[]): string {
  if (!segments.length) return 'none given by the broker'
  const rank = (s: string) => ['NSE F&O', 'BSE F&O'].indexOf(s)
  const traded = segments.filter((s) => rank(s) >= 0).sort((a, b) => rank(a) - rank(b))
  return [...traded, ...segments.filter((s) => rank(s) < 0)].join(', ')
}

/** "for today, Mon 14 Dec; the broker ends it before the next trading day". */
export function sessionDayWords(sessionDay: Day, today: Day): string {
  const day = sessionDay === today ? `for today, ${fmtShortDate(sessionDay)}` : `for ${fmtShortDate(sessionDay)}`
  return `${day}; the broker ends it before the next trading day`
}

/** "Tue 15 Dec before 09:15 IST; reminders at 08:45 and 09:05". */
export const nextLoginWords = (day: Day) => `${fmtShortDate(day)} before 09:15 IST; reminders at 08:45 and 09:05`

const HISTORY: Record<string, Badge> = {
  'client_account.added': { tone: 'neutral', word: 'Account added' },
  'client_account.changed': { tone: 'neutral', word: 'Account changed' },
  'client_account.keys_saved': { tone: 'neutral', word: 'Key and secret saved' },
  'client_account.keys_removed': { tone: 'neutral', word: 'Key and secret removed' },
  'client_account.unlinked': { tone: 'warning', word: 'Unlinked' },
  'client_account.algo_changed': { tone: 'neutral', word: 'Live trading details set' },
  'broker.logged_in': { tone: 'success', word: 'Logged in' },
  'broker.logged_out': { tone: 'neutral', word: 'Logged out' },
}

/** The account history's badge for an audit event. */
export const historyBadge = (event: string): Badge => HISTORY[event] ?? { tone: 'neutral', word: event }

/** A session log line in the status bar: its words and, for what needs attention, its tone. */
export function sessionLine(row: Pick<SessionLogRow, 'event' | 'detail' | 'account_name'>): { text: string; tone?: 'warn' | 'bad' } {
  const name = row.account_name
  switch (row.event) {
    case 'broker_login.started':
      return { text: `${name} login started` }
    case 'broker_login.page_opened':
      return { text: `Login window opened for ${name}` }
    case 'broker_login.dealer_key':
      return { text: `${name}: dealer key, pick the client` }
    case 'broker_login.finished':
      return { text: `${name} logged in` }
    case 'broker_login.failed':
      return /^the (broker refused|broker returned|return address had no access token)/.test(row.detail)
        ? { text: `${name} login refused by the broker`, tone: 'bad' }
        : { text: `${name} login failed: ${row.detail}`, tone: 'bad' }
    case 'broker_login.cancelled':
      return { text: `${name} login cancelled`, tone: 'warn' }
    case 'broker_login.reminder':
      return { text: sentence(row.detail), tone: row.detail.endsWith('the market is open') ? 'bad' : 'warn' }
    case 'broker_session.restored':
      return { text: `${name} session restored after a restart` }
    case 'broker_session.check_failed':
      return { text: `${name} session check failed: ${row.detail}`, tone: 'warn' }
    case 'broker_session.ended':
      return { text: `The broker ended ${name}’s session`, tone: 'bad' }
    case 'broker_session.expired':
      return { text: `${name}: ${row.detail}` }
    case 'broker_session.logged_out':
      return { text: row.detail === 'the account was unlinked' ? `${name} unlinked` : `${name} logged out` }
    case 'client_account.cannot_trade_segment':
      return { text: `${name}: ${row.detail}`, tone: 'warn' }
    case 'broker.read_failed': {
      const next = /next try (\d{2}:\d{2}:\d{2})$/.exec(row.detail)?.[1]
      return { text: `${name} refresh failed${next ? `, next try ${next}` : ''}`, tone: 'warn' }
    }
    case 'broker_session.margin_read':
      return { text: `${name} margin, ${row.detail}` }
    default:
      return { text: row.detail ? `${name}: ${row.detail}` : `${name}: ${row.event}` }
  }
}
