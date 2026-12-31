// The Live switch in words (brief ALG-9 A1 to A3, B2; approved preview live-trading/switch): what each client account
// still needs for a run on it to go live, as the Turn on live trading dialog shows it. The switch turns on whatever
// they show (PICK 93): by itself it sends no order; New strategy run and Modify check them again for each run. Pure,
// unit-tested.
import type { LightTone } from './lights'
import { loginBadge } from './accountWords'
import type { AccountView, AlertAddressStatus, MarketDataStatus } from '@/lib/engine/types'
import { fmtTime } from '@/lib/format'

/** One check's cell: its light and words. */
export type CheckCell = { tone: LightTone; words: string }

/** One client account's own checks: logged in today and its algo ID (B2). */
export type AccountChecks = { accountId: string; name: string; login: CheckCell; algo: CheckCell; loggedIn: boolean; algoReady: boolean }

export type LiveChecks = {
  accounts: AccountChecks[]
  /** Market Data connected with today's list, for every account (B2, PICK 95) */
  market: CheckCell & { ready: boolean }
  /** where TradingView's messages arrive; shown, not required by the switch */
  alerts: CheckCell
}

/** An account's login check: logged in today, or what it needs. */
function loginCheck(account: AccountView, today: string): CheckCell {
  if (account.state.state === 'logged_in') return { tone: 'ok', words: account.logged_in_at ? fmtTime(account.logged_in_at) : 'Logged in' }
  return { tone: 'bad', words: loginBadge(account, today, true).word }
}

/** An account's algo ID check (brief ALG-9 D1): set, marked not needed, or still to set on Client accounts. */
function algoCheck(account: AccountView): CheckCell {
  switch (account.algo.choice) {
    case 'set':
      return { tone: 'ok', words: account.algo.category ? `${account.algo.id} · category ${account.algo.category}` : account.algo.id }
    case 'not_needed':
      return { tone: 'ok', words: 'Not needed for its orders' }
    case 'not_set':
      return { tone: 'bad', words: 'Not set: Client accounts' }
  }
}

/** Market Data connected with today's list (on a day without trading, the last one). */
function marketCheck(market: MarketDataStatus | null, today: string): CheckCell & { ready: boolean } {
  if (!market || market.connection.state !== 'connected') return { tone: 'bad', words: 'Not connected: Market Data', ready: false }
  if (market.list.state === 'in_use' && market.list.trading_day === today) return { tone: 'ok', words: 'Connected · today’s list in use', ready: true }
  if (market.list.state === 'not_needed') return { tone: 'ok', words: 'Connected · no trading today', ready: true }
  return { tone: 'bad', words: 'Connected · today’s list not in use yet', ready: false }
}

/** Where TradingView's messages arrive (shown for a full picture; the switch does not need it). */
function alertsCheck(address: AlertAddressStatus | null): CheckCell {
  if (!address) return { tone: 'off', words: 'Not known yet' }
  switch (address.state.state) {
    case 'working': {
      const last = address.last_message ? ` · ${fmtTime(address.last_message.at)}` : ''
      return { tone: 'ok', words: `TradingView messages arrive at ${address.domain ?? 'the alert address'}${last}` }
    }
    case 'not_set':
      return { tone: 'warn', words: 'Not set up: TradingView alerts' }
    case 'ready':
    case 'getting':
      return { tone: 'warn', words: 'Not working yet: TradingView alerts' }
    case 'not_working':
      return { tone: 'bad', words: 'Not working: TradingView alerts' }
  }
}

/** Every linked account's checks, Market Data's and the alert address's (A2, B2). */
export function liveChecks(accounts: AccountView[], market: MarketDataStatus | null, address: AlertAddressStatus | null, today: string): LiveChecks {
  return {
    accounts: accounts
      .filter((a) => a.state.state !== 'unlinked')
      .map((a) => {
        const login = loginCheck(a, today)
        const algo = algoCheck(a)
        return { accountId: a.account_id, name: a.name, login, algo, loggedIn: login.tone === 'ok', algoReady: algo.tone === 'ok' }
      }),
    market: marketCheck(market, today),
    alerts: alertsCheck(address),
  }
}

/** What an account still needs: "until it is logged in and its algo ID is set"; `null` when its checks pass. */
export function accountNeeds(account: AccountChecks): string | null {
  const needs = [...(account.loggedIn ? [] : ['it is logged in']), ...(account.algoReady ? [] : ['its algo ID is set'])]
  return needs.length ? `until ${needs.join(' and ')}` : null
}
