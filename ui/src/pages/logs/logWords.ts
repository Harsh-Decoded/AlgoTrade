// Words of Logs and alerts (brief ALG-8c; approved previews docs/design/screens/logs-and-alerts): an alert's level, the
// day groups, what started a decision and how it ended, the chain's steps in the plan's words, an app log line's level
// and fields, who wrote an audit entry and its details. Pure, unit-tested. Times IST (addendum F.6); money and prices
// from the engine's decimal text, never through a float (standard 5.14).
import { elapsedWords, latencyWords } from '@/components/app/recordWords'
import { heldWords, rupees, runDecisionWords, sideTitle } from '@/components/app/runWords'
import { brand } from '@/lib/brand'
import { decisionRef } from '@/lib/engine/words'
import type {
  AuditActor,
  AuditKind,
  ChainOrder,
  ChangedStep,
  DecidedStep,
  DecisionLine,
  KeptAlert,
  LevelFilter,
  LogLine,
  ChainMessage,
  PlanStep,
  RunDecisionLine,
  StrikeCandidate,
  StrikeTable,
} from '@/lib/engine/types'
import { fmtClockMs, fmtHm, fmtInt, fmtLongDate, fmtPrice, fmtShortDate, fmtStrike, fmtTime, istDay, toMs } from '@/lib/format'

const capital = (text: string) => (text ? text[0]!.toUpperCase() + text.slice(1) : text)
const spaced = (text: string) => text.replaceAll('_', ' ')

// ---- Alerts and the bell (rules B1 to B3)

/** Urgent (red) for the app's error alerts, Warning (amber) for the rest (rule B3). */
export function alertLevel(level: KeptAlert['level']): { word: 'Urgent' | 'Warning'; tone: 'bad' | 'warn' } {
  return level === 'error' ? { word: 'Urgent', tone: 'bad' } : { word: 'Warning', tone: 'warn' }
}

/** "Today · Tue 15 Dec", "Mon 14 Dec". */
export function dayLabel(day: string, today: string): string {
  return day === today ? `Today · ${fmtShortDate(day)}` : fmtShortDate(day)
}

/** The alerts grouped by their IST day, in the order given (newest first). */
export function byDay<T extends { at: string }>(rows: T[], today: string): { day: string; label: string; rows: T[] }[] {
  const groups: { day: string; label: string; rows: T[] }[] = []
  for (const row of rows) {
    const day = istDay(row.at) ?? ''
    const last = groups[groups.length - 1]
    if (last && last.day === day) last.rows.push(row)
    else groups.push({ day, label: dayLabel(day, today), rows: [row] })
  }
  return groups
}

/** An alert's time in the bell: "10:45:02" today, "Mon 14 Dec 08:25:00" before. */
export function bellTime(at: string, today: string): string {
  const day = istDay(at)
  return day === today ? fmtTime(at) : `${fmtShortDate(day)} ${fmtTime(at)}`
}

/** The bell's line under its title: "1 not seen · the newest 20". */
export function bellNote(unseen: number, shown: number): string {
  const seen = unseen === 0 ? 'All seen' : `${fmtInt(unseen)} not seen`
  return `${seen} · the newest ${fmtInt(shown)}`
}

/** The tab's count of alerts not seen: "1 new". */
export const newWords = (unseen: number) => `${fmtInt(unseen)} new`

// ---- Event log: the day's decisions (rule C1)

/** What started a decision, as the list's second line says it. */
export function triggerWords(trigger: DecisionLine['trigger']): string {
  switch (trigger) {
    case 'message':
      return 'Message'
    case 'kept_message':
      return 'Market open'
    case 'timer':
      return 'Timer'
    case 'owner':
      return 'You'
    case 'start_up':
      return 'Start-up check'
    case 'match':
      return 'Minute match'
  }
}

const TIMER_ACTION: Record<string, string> = {
  roll_time: 'Roll to the next expiry',
  hedge_buy_time: 'Buy tonight’s hedge',
  hedge_sell_time: 'Sell last night’s hedge',
  max_loss: 'Max loss reached: square off',
  signals_missing: 'Signals missing: square off',
  expiry_settlement: 'Settled at expiry',
}

const OWNER_ACTION: Record<string, string> = {
  modify: 'Modify: square off and start again',
  stop: 'Stop & square off',
  square_off_everything: 'Square off everything',
  take_position: 'Take the position',
  square_off_leftovers: 'Square off the leftovers',
  stop_new_orders: 'Stop new orders',
}

/** A side as the messages send it, in words ("Long"); anything else as sent. */
const sideWord = (side: string) => sideTitle(side) ?? side

/** The candle a message closed: "11:23 candle". */
const candleWords = (message: ChainMessage) => `${fmtHm(message.candle_time)} candle`

/** A run's part of a message line: "holds Long" when it already holds the side (the outcome badge says No action). */
const messageRunWords = (run: RunDecisionLine) =>
  run.action === 'no_action' && run.reason === 'same_side' ? `holds ${heldWords(run.held)}` : runDecisionWords(run)

/** What was decided, the list's third line (approved preview: "Enter Long", "Long · 11:23 candle: holds Long"). */
export function decisionWhat(line: DecisionLine): string {
  const runs = line.runs.map((run) => capital(runDecisionWords(run)))
  switch (line.trigger) {
    case 'message': {
      const head = line.message ? `${sideWord(line.message.side)} · ${candleWords(line.message)}` : sideWord(line.asked)
      if (line.runs.length === 0) return `${head}: ${line.reason === 'no_strategy_runs' ? 'no strategy run takes it' : spaced(line.reason)}`
      const acting = line.runs.filter((run) => run.action !== 'no_action').map((run) => capital(runDecisionWords(run)))
      if (acting.length > 0) return acting.join('; ')
      return `${head}: ${line.runs.map(messageRunWords).join('; ')}`
    }
    case 'kept_message': {
      const what = runs.join('; ') || 'No action'
      return line.message ? `${what}, on the kept message ${decisionRef(line.message.decision_id)}` : what
    }
    case 'timer':
      return TIMER_ACTION[line.asked] ?? capital(spaced(line.asked))
    case 'owner':
      return OWNER_ACTION[line.asked] ?? capital(spaced(line.asked))
    case 'start_up':
    case 'match':
      return `Could not tell what it holds: ${spaced(line.reason)}`
  }
}

/** The run or runs a decision concerns: "NIFTY ADC TF #1", "2 runs"; none when no run took the message. */
export function runsWords(line: DecisionLine): string | null {
  if (line.runs.length === 0) return null
  if (line.runs.length === 1) return line.runs[0]!.label
  return `${line.runs.length} runs`
}

export type OutcomeTone = 'success' | 'destructive' | 'warning' | 'info' | 'neutral'

/** How a decision ended (rule C1): Traded, Not placed and why, No action. */
export function decisionOutcome(line: DecisionLine): { word: string; tone: OutcomeTone } {
  if (line.trigger === 'message' && line.action === 'no_action') {
    return line.reason === 'market_closed' ? { word: 'Kept for the open', tone: 'info' } : { word: 'No action', tone: 'neutral' }
  }
  const acting = line.runs.filter((run) => run.action !== 'no_action')
  if (acting.length === 0) return { word: 'No action', tone: 'neutral' }
  if (acting.some((run) => run.outcome === 'placed')) return { word: 'Traded', tone: 'success' }
  if (acting.some((run) => run.outcome === null)) return { word: 'Preparing', tone: 'info' }
  if (acting.some((run) => run.outcome === 'margin_short')) return { word: 'Not placed: margin short', tone: 'destructive' }
  if (acting.some((run) => run.outcome === 'margin_not_checked')) return { word: 'Not placed: margin not checked', tone: 'destructive' }
  return { word: 'Not placed', tone: 'destructive' }
}

/** "5092", "D-5092", "d 5092": the number to go to; null for anything else. */
export function parseDecisionNumber(text: string): number | null {
  const m = /^\s*(?:d\s*-?\s*)?(\d{1,15})\s*$/i.exec(text)
  if (!m) return null
  const n = Number(m[1])
  return Number.isSafeInteger(n) && n > 0 ? n : null
}

/** The switch's words: "Show the 154 messages with nothing to do". */
export const nothingToDoSwitch = (n: number | null) =>
  n === null || n === 0 ? 'Show the messages with nothing to do' : `Show the ${fmtInt(n)} ${n === 1 ? 'message' : 'messages'} with nothing to do`

/** The note under the list while they are hidden. */
export const hiddenNote = (n: number) =>
  `${fmtInt(n)} ${n === 1 ? 'message' : 'messages'} with nothing to do ${n === 1 ? 'is' : 'are'} hidden. The switch above shows them.`

// ---- Event log: the chain (rules C2, C3)

/** A step's time: "09:15:00.006" on the chain's day, "Mon 15:30:02.104" on another. */
export function stepTime(at: string, chainDay: string | null): string {
  const day = istDay(at)
  if (day === chainDay || day === null) return fmtClockMs(at)
  return `${fmtShortDate(day).slice(0, 3)} ${fmtClockMs(at)}`
}

/** The message step's title and its facts (approved preview: "EMA Band · NIFTY · Short · 15:25 candle · accepted in 2 ms"). */
export function messageWords(step: { message: ChainMessage; handled_us: number | null; kept: boolean }): { title: string; facts: string } {
  const m = step.message
  const accepted = step.handled_us !== null ? ` · accepted in ${latencyWords(step.handled_us)} (secret code, strategy, candle finished, not a repeat)` : ''
  const kept = step.kept ? ' · not traded when it came: kept for the 09:15 open' : ''
  return {
    title: step.kept ? 'Message received, kept for the open' : 'Message received',
    facts: `${m.strategy} · ${m.instrument} · ${sideWord(m.side)} · ${candleWords(m)}${accepted}${kept}`,
  }
}

const HELD: Record<string, string> = { long: 'Long', short: 'Short', flat: 'nothing' }

const REASON: Record<string, string> = {
  side_differs: 'the side differs',
  same_side: 'already held',
  roll_due: 'expiry day, 13:30',
  hedge_buy_due: 'the hedge is bought at 15:15',
  hedge_sale_due: 'the hedge is sold at 09:16',
  market_closed: 'kept for the 09:15 open',
}

const SIDES = ['long', 'short', 'flat']

/** One run's decision in words (approved preview: "NIFTY EMA Band #1 held Long; the kept message asks Short: Reverse to Short (the side differs)"). */
export function decidedWords(step: DecidedStep): { title: string; text: string } {
  const held = HELD[step.held] ?? spaced(step.held)
  const action = step.action === 'no_action' ? 'no action' : capital(runDecisionWords(step))
  const why = REASON[step.reason] ?? spaced(step.reason)
  // The reason once: "Square off (by owner)" says it already.
  const did = action.includes('(') ? action : `${action} (${why})`
  const latency = step.latency_us !== null && step.trigger === 'message' ? ` · ${latencyWords(step.latency_us)} after the message` : ''
  if (step.trigger === 'message') return { title: 'Decided', text: `${step.label} held ${held}; the message asks ${sideWord(step.asked)}: ${did}${latency}` }
  if (step.trigger === 'timer' && SIDES.includes(step.asked))
    return { title: 'Decided at the open', text: `${step.label} held ${held}; the kept message asks ${sideWord(step.asked)}: ${did}` }
  if (step.trigger === 'timer') return { title: `Timer: ${TIMER_ACTION[step.asked] ?? spaced(step.asked)}`, text: `${step.label} held ${held}: ${did}` }
  if (step.trigger === 'owner') return { title: `Your action: ${OWNER_ACTION[step.asked] ?? spaced(step.asked)}`, text: `${step.label} held ${held}: ${did}` }
  const who = step.trigger === 'start_up' ? 'The start-up check' : 'The minute match'
  return { title: who, text: `${step.label} held ${held}: it could not tell what the run holds (${why})` }
}

const EXPIRY_REASON: Record<string, string> = {
  nearest: 'the nearest expiry',
  expiry_day: 'the old expiry ends today, so a new position uses the next one',
  day_before_expiry: 'the day before expiry, a new position uses the next one',
}

const isLegsTable = (table: StrikeTable): table is Extract<StrikeTable, { rows: StrikeCandidate[] }> => 'rows' in table

/** An order plan's title and its words (approved preview: "Order plan: strike 24300 in 22 Dec"). */
export function planWords(step: PlanStep): { title: string; text: string } {
  const expiry = step.expiry ? fmtShortDate(step.expiry).slice(4) : null
  const waited = step.prepared_ms !== null && step.prepared_ms >= 100 ? `Waited ${elapsedWords(step.prepared_ms)} for fresh prices. ` : 'Prices were fresh. '
  const expiryWords = expiry && step.expiry_reason ? `Expiry ${expiry}: ${EXPIRY_REASON[step.expiry_reason] ?? spaced(step.expiry_reason)}. ` : ''
  const table = step.strike_table
  switch (step.step) {
    case 'open_legs': {
      const title = step.strike && expiry ? `Order plan: strike ${fmtStrike(step.strike)} in ${expiry}` : 'Order plan: open the legs'
      if (!table || !isLegsTable(table)) return { title, text: `${waited}${expiryWords}`.trim() }
      const priced = table.rows.filter((row) => row.difference !== null).length
      const looked = `Spot ${fmtPrice(table.spot)}, ATM ${fmtStrike(table.atm)}; ${fmtInt(table.rows.length)} strikes looked at, ${fmtInt(priced)} with a call and a put traded in the last 60 s:`
      return { title, text: `${waited}${expiryWords}${looked}` }
    }
    case 'buy_hedge': {
      const title = step.strike && expiry ? `Order plan: hedge ${fmtStrike(step.strike)} in ${expiry}` : 'Order plan: buy the hedge'
      if (!table || isLegsTable(table)) return { title, text: `${expiryWords}`.trim() }
      return { title, text: `${expiryWords}Spot ${fmtPrice(table.spot)}; the hedge’s level ${fmtPrice(table.level)}, the nearest listed strike ${fmtStrike(table.strike)}.` }
    }
    case 'sell_hedge':
      return { title: 'Order plan: sell the hedge', text: '' }
    case 'close_legs':
      return { title: 'Order plan: square off the legs', text: '' }
    case 'close_lone_leg':
      return { title: 'Order plan: close the lone leg', text: '' }
    case 'close_leftovers':
      return { title: 'Order plan: square off what is left', text: '' }
    default:
      return { title: `Order plan: ${spaced(step.step)}`, text: '' }
  }
}

/** The margin check of a plan, when it had one, went ahead without one or stopped it (approved preview: "Margin checked: enough"). */
export function marginWords(step: PlanStep): { title: string; text: string; tone: 'ok' | 'warn' | 'error' } | null {
  const needed = step.margin_required ? `${rupees(step.margin_required)} needed` : null
  const available = step.margin_available ? `${rupees(step.margin_available)} available` : null
  const freed = step.margin_freed && !/^0(\.0+)?$/.test(step.margin_freed) ? ` + ${rupees(step.margin_freed)} the legs it closes free` : ''
  const amounts = [needed, available ? `${available}${freed}` : null].filter(Boolean).join(' · ')
  switch (step.outcome) {
    case 'placed':
      // rules Y2, Y7: no figure from the broker's calculator, or not known what the legs it closes free
      if (step.margin_detail) return { title: 'Margin not known: sent without it', text: `${capital(step.margin_detail)}.`, tone: 'warn' }
      return needed ? { title: 'Margin checked: enough', text: amounts, tone: 'ok' } : null
    case 'margin_short': {
      const missing = missingMargin(step)
      return { title: 'Margin short: nothing sent', text: `${amounts}${missing ? ` · ${rupees(missing)} missing` : ''}`, tone: 'error' }
    }
    case 'margin_not_checked':
      return { title: 'Margin not checked: nothing sent', text: step.margin_detail ?? amounts, tone: 'error' }
    case 'not_placed':
      return { title: 'Not placed: nothing sent', text: step.margin_detail ?? '', tone: 'error' }
  }
}

/** Needed less available and freed, worked on paise as whole numbers (never a float). */
export function missingMargin(step: Pick<PlanStep, 'margin_required' | 'margin_available' | 'margin_freed'>): string | null {
  const paise = (text: string | null) => {
    if (text === null || !/^-?\d+(\.\d{1,2})?$/.test(text)) return text === null ? 0n : null
    const [whole = '0', fraction = ''] = text.replace('-', '').split('.')
    const value = BigInt(whole) * 100n + BigInt(fraction.padEnd(2, '0'))
    return text.startsWith('-') ? -value : value
  }
  const [required, available, freed] = [paise(step.margin_required), paise(step.margin_available), paise(step.margin_freed)]
  if (step.margin_required === null || required === null || available === null || freed === null) return null
  const missing = required - available - freed
  if (missing <= 0n) return null
  return `${missing / 100n}.${String(missing % 100n).padStart(2, '0')}`
}

/** The strike table's rows nearest the chosen one (approved preview: three either side), and how many are left out. */
export function nearestStrikes(rows: StrikeCandidate[], chosen: string | null, around = 3): { rows: StrikeCandidate[]; hidden: number } {
  const at = rows.findIndex((row) => row.verdict === 'chosen' || (chosen !== null && row.strike === chosen))
  if (at < 0 || rows.length <= around * 2 + 1) return { rows, hidden: 0 }
  const start = Math.max(0, Math.min(at - around, rows.length - (around * 2 + 1)))
  const shown = rows.slice(start, start + around * 2 + 1)
  return { rows: shown, hidden: rows.length - shown.length }
}

const VERDICT: Record<string, string> = {
  chosen: 'chosen',
  not_smallest: '',
  outside_window: 'outside 4% of ATM',
  no_call: 'no call price',
  no_put: 'no put price',
  call_too_old: 'call price older than 60 s',
  put_too_old: 'put price older than 60 s',
  call_ahead_of_clock: 'call price ahead of the clock',
  put_ahead_of_clock: 'put price ahead of the clock',
}

/** Why a strike was left out, in words; empty for one that simply had a larger difference. */
export const verdictWords = (verdict: string) => VERDICT[verdict] ?? spaced(verdict)

/** When a candidate's prices traded: the older of the call's and the put's (the one its freshness hangs on). */
export function pricesAt(row: StrikeCandidate): string | null {
  const times = [row.call?.at, row.put?.at].filter((t): t is string => !!t)
  if (times.length === 0) return null
  return times.reduce((a, b) => (toMs(a) <= toMs(b) ? a : b))
}

/** An orders step's title: "Close the Long: 4 orders, all filled". */
export function ordersTitle(whatFor: string, rows: ChainOrder[]): string {
  if (rows.length > 0 && rows.every((row) => row.settlement)) return `${whatFor}: settled at expiry`
  if (rows.length > 0 && rows.every((row) => row.adjustment)) return whatFor
  const filled = rows.filter((row) => row.filled_at !== null).length
  const ended = rows.filter((row) => row.filled_at === null && row.cancelled_at !== null)
  const endedWord = (row: ChainOrder) => (row.live ? (LIVE_ENDED[row.live.state] ?? 'cancelled') : 'cancelled')
  const endings = [...new Set(ended.map(endedWord))].map((word) => `${ended.filter((row) => endedWord(row) === word).length} ${word}`)
  const open = rows.length - filled - ended.length
  const count = `${fmtInt(rows.length)} ${rows.length === 1 ? 'order' : 'orders'}`
  if (filled === rows.length) return `${whatFor}: ${count}, ${rows.length === 1 ? 'filled' : 'all filled'}`
  const parts = [filled ? `${filled} filled` : '', ...endings, open ? `${open} waiting` : ''].filter(Boolean)
  return `${whatFor}: ${count}, ${parts.join(', ')}`
}

/** A live order that ended without a fill, in the step's title. */
const LIVE_ENDED: Record<string, string> = { cancelled: 'cancelled', rejected: 'rejected', not_sent: 'not sent', not_found: 'not at the broker' }

/**
 * A live order's own facts in the chain (brief ALG-9 G1): its tag and the broker's order number under the contract,
 * its try, where it stands when it has not filled, its trades, and the price it was sent at.
 */
export function liveOrderWords(row: ChainOrder): { ref: string; tries: string | null; state: { text: string; tone: 'ok' | 'warn' | 'error' | 'muted'; sub: string | null } | null; trades: string | null; sent: string } | null {
  const live = row.live
  if (!live) return null
  const ref = live.broker_order_id ? `${live.tag} · broker ${live.broker_order_id}` : live.tag
  const tries = live.tries_at_most > 1 ? `try ${live.try_number} of ${live.tries_at_most}` : null
  const best = live.best_price ? ` (best ${row.side === 'buy' ? 'ask' : 'bid'} ${fmtPrice(live.best_price)})` : ''
  const sent = live.order_type === 'limit' && live.limit_price ? `limit ${fmtPrice(live.limit_price)}${best}` : 'market'
  const trades =
    live.trades.length === 0
      ? null
      : live.trades.length === 1
        ? `trade ${live.trades[0]!.trade_number}`
        : `${fmtInt(live.trades.length)} trades: ${live.trades.map((t) => `${fmtInt(t.units)} at ${fmtPrice(t.price)}`).join(', ')}`
  return { ref, tries, state: liveStateWords(row), trades, sent }
}

/** Where a live order stands when it has not filled: the Filled column's words. */
function liveStateWords(row: ChainOrder): { text: string; tone: 'ok' | 'warn' | 'error' | 'muted'; sub: string | null } | null {
  const live = row.live!
  const at = row.cancelled_at ? ` ${fmtClockMs(row.cancelled_at)}` : ''
  const lots = row.lots ?? 0
  switch (live.state) {
    case 'filled':
      return null
    case 'cancelled':
      return { text: `cancelled${at}`, tone: 'muted', sub: live.detail ?? (live.filled_lots > 0 ? `${live.filled_lots} of ${lots} lots filled first` : 'not filled by its check') }
    case 'rejected':
      return { text: `rejected${at}`, tone: 'error', sub: live.detail }
    case 'not_sent':
      return { text: 'not sent', tone: 'error', sub: live.detail }
    case 'not_found':
      return { text: 'not at the broker', tone: 'error', sub: live.detail ?? 'not in the order book after an unknown outcome' }
    case 'part_filled':
      return { text: `${live.filled_lots} of ${lots} lots filled`, tone: 'warn', sub: 'the rest still open' }
    case 'cancel_sent':
      return { text: 'cancel sent', tone: 'warn', sub: 'not filled by its check' }
    case 'outcome_unknown':
      return { text: 'outcome unknown', tone: 'warn', sub: 'the order book is read before anything is sent again' }
    case 'found':
      return { text: 'found at the broker', tone: 'warn', sub: 'after an unknown outcome' }
    case 'sent':
      return { text: 'sent, no answer yet', tone: 'warn', sub: null }
    default:
      return { text: 'open at the broker', tone: 'warn', sub: null }
  }
}

/** "1 of 2": an order's child among the orders of its contract and side in this step. */
export function childOf(row: ChainOrder, rows: ChainOrder[]): string | null {
  if (row.child === null) return null
  const children = rows.filter((other) => other.contract === row.contract && other.side === row.side && other.attempt === row.attempt).length
  return `${row.child} of ${Math.max(children, row.child)}`
}

/** How long a fill waited for its price, when it waited (approved preview: "waited 0.95 s"). */
export function waitedWords(row: ChainOrder): string | null {
  if (!row.sent_at || !row.filled_at) return null
  const ms = toMs(row.filled_at) - toMs(row.sent_at)
  return ms >= 100 ? `waited ${(ms / 1000).toFixed(2)} s` : null
}

/** The quote a fill used (Q-16): a buy at the ask, a sell at the bid. */
export function quoteUsed(row: ChainOrder): string | null {
  if (row.settlement) return 'intrinsic value at expiry'
  if (!row.quote_at) return null
  return `${row.side === 'buy' ? 'ask' : 'bid'} at ${fmtClockMs(row.quote_at)}`
}

const PAUSE: Record<string, string> = {
  by_owner: 'by you',
  order_failed: 'an order failed',
  margin_short: 'margin short',
  margin_not_checked: 'margin not checked',
  signals_missing: 'signals missing',
  positions_checked: 'positions checked',
  modifying: 'modifying',
}

const STOP: Record<string, string> = { by_owner: 'by you', max_loss: 'max loss' }

/** A run's status as stored, in words: "Following", "Paused (margin short)", "Stopped (max loss)". */
export function statusWords(status: string): string {
  if (status === 'following') return 'Following'
  const [kind, reason = ''] = status.split(':')
  if (kind === 'paused') return `Paused (${PAUSE[reason] ?? spaced(reason)})`
  if (kind === 'stopped') return `Stopped (${STOP[reason] ?? spaced(reason)})`
  return capital(spaced(status))
}

/** A run's change (approved preview: "Long → Reversing to Short"; "Following → Paused (margin short) · alert sent"). */
export function changedWords(step: ChangedStep): { title: string; text: string } {
  const alert = step.alert ? ' · alert sent' : ''
  const detail = step.detail ?? ''
  if (step.status_before !== null && step.status_before !== step.status_after) {
    const title = `${statusWords(step.status_before)} → ${statusWords(step.status_after)}${alert}`
    return { title, text: [step.words, detail].filter(Boolean).join(' · ') }
  }
  if (step.state_before !== step.state_after) {
    return { title: `${step.state_before} → ${step.state_after}${alert}`, text: [step.words === step.state_after ? '' : step.words, detail].filter(Boolean).join(' · ') }
  }
  return { title: `${step.words}${alert}`, text: detail }
}

/** A trace id in short, as the chain shows it: its first 8 characters. */
export const shortTrace = (traceId: string) => `${traceId.replaceAll('-', '').slice(0, 8)}…`

// ---- App log (rule D1) and the Live log (rule D2)

/** The App log's level filter, as its select says it. */
export const LEVEL_FILTERS: { value: LevelFilter; label: string }[] = [
  { value: 'warnings_and_errors', label: 'Warnings and errors' },
  { value: 'info_and_up', label: 'Info and up' },
  { value: 'everything', label: 'Everything' },
]

/** A line's level in words and its tone. */
export function lineLevel(line: Pick<LogLine, 'level' | 'unreadable'>): { word: string; tone: 'info' | 'warn' | 'bad' | 'muted' } {
  if (line.unreadable) return { word: 'Unreadable', tone: 'warn' }
  switch (line.level) {
    case 'ERROR':
      return { word: 'Error', tone: 'bad' }
    case 'WARN':
      return { word: 'Warning', tone: 'warn' }
    case 'INFO':
      return { word: 'Info', tone: 'info' }
    case 'DEBUG':
      return { word: 'Debug', tone: 'muted' }
    case 'TRACE':
      return { word: 'Trace', tone: 'muted' }
    default:
      return { word: line.level ?? 'Unknown', tone: 'muted' }
  }
}

/** The fields every line carries, shown in other places of the row. */
const COMMON = new Set(['ts', 'level', 'service', 'version', 'environment', 'mode', 'trace_id', 'event', 'message', 'target', 'decision_id', 'run_id'])

/** A field's value as the line shows it: text without its quotes. */
export function fieldValue(json: string): string {
  if (json.startsWith('"') && json.endsWith('"') && json.length >= 2) {
    try {
      const v: unknown = JSON.parse(json)
      if (typeof v === 'string') return v
    } catch {
      return json
    }
  }
  return json
}

/** A line's own fields on one line: "action no_action · reason same_side · latency_us 3912". */
export function otherFields(line: LogLine): string {
  return line.fields
    .filter((field) => !COMMON.has(field.name))
    .map((field) => `${field.name} ${fieldValue(field.value)}`)
    .join(' · ')
}

/** "1–100 of 1,486 lines · Older", "1–24 of 24 lines with 5092", "1 line with 5092"; the total only once the whole file was read. */
export function logPagerWords(first: number, shown: number, matched: number | null, search: string, older: boolean): string {
  const range = shown === 0 ? '0' : shown === 1 ? fmtInt(first) : `${fmtInt(first)}–${fmtInt(first + shown - 1)}`
  const total = matched !== null ? ` of ${fmtInt(matched)}` : ''
  const lines = (matched ?? shown) === 1 ? 'line' : 'lines'
  const what = search.trim() ? ` ${lines} with ${search.trim()}` : ` ${lines}`
  return `${range}${total}${what}${older ? ' · Older' : ''}`
}

/** The note of the Warnings and errors view (approved preview). */
export function warningsNote(warnings: number, errors: number, isToday: boolean): string {
  const count = (n: number, one: string, many: string) => (n === 0 ? `no ${many}` : `${fmtInt(n)} ${n === 1 ? one : many}`)
  const day = isToday ? ' today' : ''
  const head = `${capital(count(warnings, 'warning', 'warnings'))} and ${count(errors, 'error', 'errors')}${day}.`
  return warnings + errors === 0 ? head : `${head} Each warning that needs you also raised an alert (Alerts tab).`
}

// ---- Audit log (rule E1)

/** Who wrote an entry: You, the app, TradingView. */
export function whoWord(actor: AuditActor): string {
  return actor === 'operator' ? 'You' : actor === 'system' ? brand.product : 'TradingView'
}

/** The Audit log's kind filter (rule E1), in the order the select lists them. */
export const AUDIT_KINDS: { value: AuditKind; label: string }[] = [
  { value: 'messages', label: 'Messages and decisions' },
  { value: 'runs', label: 'Runs and paper' },
  { value: 'strategies', label: 'Strategies' },
  { value: 'accounts', label: 'Client accounts and broker' },
  { value: 'market_data', label: 'Market Data and instruments' },
  { value: 'alert_address', label: 'Alert address' },
  { value: 'app', label: 'App' },
]

/** An audit entry's details as names and values; a change shows "before → after". */
export function auditDetails(details: Record<string, unknown> | null): { name: string; value: string }[] {
  if (!details || typeof details !== 'object') return []
  const text = (v: unknown): string => (v === null ? 'none' : typeof v === 'string' ? v : JSON.stringify(v))
  return Object.entries(details).map(([name, value]) => {
    if (value && typeof value === 'object' && !Array.isArray(value) && 'before' in value && 'after' in value) {
      const change = value as { before: unknown; after: unknown }
      return { name, value: `${text(change.before)} → ${text(change.after)}` }
    }
    return { name, value: text(value) }
  })
}

/** An entry's time: "11:24:01.205" on one day's page, "15 Dec 08:52:14.310" over all days (approved preview). */
export function auditTime(at: string, allDays: boolean): string {
  if (!allDays) return fmtClockMs(at)
  const day = fmtLongDate(istDay(at))
  return `${day.slice(0, day.lastIndexOf(' '))} ${fmtClockMs(at)}`
}
