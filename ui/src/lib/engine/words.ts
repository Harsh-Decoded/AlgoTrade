// What an alert receipt means, in the plan's words (addendum C.1), for the Dashboard rows, TradingView alerts > Received
// and the status bar's latest event. Pure, unit-tested.
import type { ReceiptRow } from './types'

/** The receiver's address as host and port: "127.0.0.1:8442/hooks/tradingview" → "127.0.0.1:8442". */
export const hostPort = (address: string) => address.split('/')[0] ?? address

/** The decision id as shown everywhere: D-1046. */
export const decisionRef = (id: number) => `D-${id}`

/** A side as sent, in words: Long, Short, Flat; anything else as sent. */
export function sideWord(side: string | null): string | null {
  if (side === null) return null
  const s = side.trim().toLowerCase()
  return s === 'long' ? 'Long' : s === 'short' ? 'Short' : s === 'flat' ? 'Flat' : side
}

const FIELD_WORD: Record<string, string> = {
  strategy: 'strategy',
  instrument: 'instrument',
  side: 'side',
  previous_side: 'previous side',
  side_since: 'side since',
  side_since_price: 'side since price',
  candle_time: 'candle time',
  script_version: 'script version',
  secret: 'secret code',
}

/** Why nothing was done on a message: its strategy has no run there, or the reason every run that got it gave. */
const NO_ACTION_WHY: Record<string, string> = {
  no_strategy_runs: 'no strategy runs',
  runs_differ: 'each run says why',
  not_decided_in_time: 'not decided in time',
  same_side: 'already held',
  orders_pending: 'orders out',
  run_paused: 'run paused',
  run_stopped: 'run stopped',
  needs_attention: 'run needs attention',
  new_orders_stopped: 'new orders are stopped',
  market_closed: 'kept for the 09:15 open',
  side_began_before_start: 'side began before the run started',
  waiting_for_market_data: 'waits for Market Data',
  waiting_for_instrument_list: 'waits for today’s instrument list',
  waiting_for_broker_login: 'waits for the broker login',
  waiting_for_paper_money: 'waits for paper money',
  waiting_for_broker_match: 'waits for the match with the broker',
}

/** Why a request was ignored or rejected, as a short phrase. */
export function reasonWords(row: Pick<ReceiptRow, 'reason' | 'decision_id'>): string {
  const ref = row.decision_id === null ? '' : ` as ${decisionRef(row.decision_id)}`
  switch (row.reason) {
    case 'duplicate':
      return `same candle${ref}`
    case 'older_candle':
      return row.decision_id === null ? 'older candle' : `older candle than ${decisionRef(row.decision_id)}`
    case 'wrong_secret':
      return 'wrong secret code'
    case 'unknown_strategy':
      return 'unknown strategy'
    case 'invalid_json':
      return 'not JSON'
    case 'body_too_large':
      return 'body over 4 KB'
    case 'retired_strategy':
      return 'retired strategy'
    case 'no_secret_code':
      return 'secret code not on this PC'
    case 'side_not_sent':
      return 'side not sent'
    case 'not_mapped':
      return 'not mapped'
    case 'not_on_candles':
      return 'not on the strategy’s candles'
    case 'candle_not_finished':
      return 'candle not finished'
    case 'late':
      return 'late'
  }
  const field = /^(missing|invalid)_(.+)$/.exec(row.reason)
  if (field) return `${field[1] === 'missing' ? 'no' : 'bad'} ${FIELD_WORD[field[2]!] ?? field[2]!.replaceAll('_', ' ')}`
  return row.reason.replaceAll('_', ' ')
}

export type ResultTone = 'neutral' | 'success' | 'warning' | 'destructive'
export type Result = { badge: string; tone: ResultTone; why: string }

/** A message its runs traded on that sent nothing (brief ALG-8 B8): the first refusal names the Result. */
const NOTHING_SENT: Record<string, Result> = {
  margin_short: { badge: 'Margin short', tone: 'destructive', why: 'nothing sent, the run paused' },
  margin_not_checked: { badge: 'Margin not checked', tone: 'destructive', why: 'nothing sent, the run paused' },
  not_placed: { badge: 'Not placed', tone: 'warning', why: 'nothing sent' },
}

/**
 * The Result column: a badge in words and tone, and why. A decided message is Traded only when a run sent orders on it;
 * otherwise its reason (brief ALG-8 B8). While a run that will trade prepares its orders (fresh prices, margin) it is
 * Preparing.
 */
export function resultOf(row: ReceiptRow): Result {
  if (row.outcome === 'ignored') return { badge: 'Ignored', tone: 'warning', why: reasonWords(row) }
  if (row.outcome === 'rejected') return { badge: 'Rejected', tone: 'destructive', why: reasonWords(row) }
  if (!row.decision) return { badge: 'Accepted', tone: 'neutral', why: 'decision pending' }
  if (row.decision.action === 'no_action') return { badge: 'No action', tone: 'neutral', why: NO_ACTION_WHY[row.decision.reason] ?? row.decision.reason.replaceAll('_', ' ') }
  const trades = row.decision.runs.filter((line) => line.action !== 'no_action')
  if (trades.some((line) => line.outcome === 'placed')) return { badge: 'Traded', tone: 'success', why: 'orders sent' }
  const refused = trades.length > 0 && trades.every((line) => line.outcome !== null) ? NOTHING_SENT[trades[0]!.outcome!] : undefined
  return refused ?? { badge: 'Preparing', tone: 'neutral', why: 'checking prices and margin' }
}

/**
 * One line for the status bar: "alert DEMO NIFTY Long, no action", "alert ignored, same candle again", "alert rejected,
 * ADC TF BANKNIFTY not mapped" (the strategy and instrument it named, when it named them).
 */
export function eventLine(row: ReceiptRow): string {
  if (row.outcome === 'ignored') return row.reason === 'duplicate' ? 'alert ignored, same candle again' : `alert ignored, ${reasonWords(row)}`
  if (row.outcome === 'rejected') return ['alert rejected,', row.strategy, row.instrument, reasonWords(row)].filter(Boolean).join(' ')
  const what = ['alert', row.strategy, row.instrument, sideWord(row.side)].filter(Boolean).join(' ')
  return `${what}, ${row.decision ? resultOf(row).badge.toLowerCase() : 'deciding'}`
}
