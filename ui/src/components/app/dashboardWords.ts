// The Dashboard's strategy runs in words (brief ALG-8 rule I7, PICK 35; approved preview docs/design/screens/dashboard):
// each run's next step, today's P&L of all runs, today's schedule, the stopped runs' count and the login a client account
// still needs. Pure, unit-tested.
import type { AccountView, RunCard, RunsPublished, ScheduledAction } from '@/lib/engine/types'
import { istDay } from '@/lib/format'
import { isAppLoginAhead } from './accountWords'
import { rollTo, sumAmounts, whenWords } from './runWords'

/** The runs the runs card shows: every run that is not stopped. */
export const liveRuns = (runs: RunCard[]) => runs.filter((r) => r.status !== 'stopped')

const NEXT_SHORT: Record<string, string> = { roll: 'roll', hedge_buy: 'buy hedge', hedge_sale: 'sell hedge', kept_message: 'match the kept message' }

/**
 * The runs card's Next column: "13:30 roll to 22 Dec", "Wed 09:16 sell hedge", "13:30 square off (rolls stopped)" while new
 * orders and rolls are stopped, "Resume or Modify" for a paused run with nothing timed, "Check positions" while the run
 * needs attention, "—" otherwise.
 */
export function runNextWords(card: RunCard, today: string, rollsStopped: boolean): string {
  if (card.attention) return 'Check positions'
  const next = card.schedule[0]
  if (!next) return card.status === 'paused' ? 'Resume or Modify' : '—'
  const what = next.kind === 'roll' && rollsStopped ? 'square off (rolls stopped)' : `${NEXT_SHORT[next.kind] ?? next.what.charAt(0).toLowerCase() + next.what.slice(1)}${rollTo(next)}`
  return next.waits ? `waiting: ${what}` : `${whenWords(next.at, today)} ${what}`
}

/** "1 stopped run: see Running strategies"; null when none is stopped. */
export function stoppedRunsWords(runs: RunCard[]): string | null {
  const stopped = runs.length - liveRuns(runs).length
  if (stopped === 0) return null
  return `${stopped} stopped ${stopped === 1 ? 'run' : 'runs'}: see Running strategies`
}

/** Today's P&L counts every run that is not stopped and every run stopped today: what they booked today counts too. */
export function todayRuns(runs: RunCard[], today: string): RunCard[] {
  return runs.filter((r) => r.status !== 'stopped' || (r.stopped_at !== null && istDay(r.stopped_at) === today))
}

/** The sum of the runs' P&L today, exactly (standard 5.14); null when one of them is not known (rule E6). */
export const todayTotal = (runs: RunCard[]) => sumAmounts(runs.map((r) => (r.money.unknown ? null : r.money.today)))

/** One line of today's schedule. */
export type ScheduleRow = { key: string; time: string; words: string; waits: boolean }

/** 15:45 IST, when options stop trading (brief ALG-24 N1). */
const MARKET_CLOSE_UTC = 'T10:15:00Z'

/**
 * Today's schedule, every run's timed actions still to come, soonest first, each "{run}: {what}"; while the market is
 * open and a run is not stopped, the 15:45 close is among them, when today's P&L is kept (rule E4).
 */
export function scheduleRows(published: Pick<RunsPublished, 'schedule' | 'market_open' | 'runs'>, today: string): ScheduleRow[] {
  const actions: (ScheduledAction | { at: string; close: true })[] = [...published.schedule]
  if (published.market_open && liveRuns(published.runs).length > 0) actions.push({ at: `${today}${MARKET_CLOSE_UTC}`, close: true })
  actions.sort((a, b) => Date.parse(a.at) - Date.parse(b.at))
  return actions.map((a, i) =>
    'close' in a
      ? { key: 'close', time: whenWords(a.at, today), words: 'Market closes: today’s P&L kept', waits: false }
      : { key: `${a.run_id}-${a.kind}-${i}`, time: a.waits ? 'waiting' : whenWords(a.at, today), words: `${a.label}: ${a.what}`, waits: a.waits },
  )
}

/** A client account whose runs wait for today's login (the Dashboard's banner, approved preview "Before the open"); none
 *  while the app's own login is still ahead (brief ALG-25). */
export type LoginNeeded = { accountId: string; name: string; title: string; body: string }

export function loginsNeeded(accounts: AccountView[], runs: RunCard[]): LoginNeeded[] {
  const needed: LoginNeeded[] = []
  for (const account of accounts) {
    if (account.state.state !== 'log_in_needed' && account.state.state !== 'ended') continue
    if (isAppLoginAhead(account)) continue
    const theirs = liveRuns(runs).filter((r) => r.account_id === account.account_id)
    if (theirs.length === 0) continue
    const hedge = theirs.find((r) => r.positions.some((p) => p.kind === 'hedge'))
    const subject = theirs.length === 1 ? 'Its run sends' : `Its ${theirs.length} runs send`
    const sales = theirs.filter((r) => r.positions.some((p) => p.kind === 'hedge')).length === 1 ? 'hedge sale' : 'hedge sales'
    const tail = hedge ? `, not even the ${hedge.settings.hedge_sell_at} ${sales}` : ''
    needed.push({
      accountId: account.account_id,
      name: account.name,
      title: `${account.name} needs today’s login`,
      body: `${subject} no order until then${tail}.`,
    })
  }
  return needed
}
