// What an alert receipt means, in the plan's words (addendum C.1), for the Dashboard rows and the status bar's latest
// event. Pure, unit-tested.
import type { ReceiptRow } from './types'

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
  candle_time: 'candle time',
  secret: 'secret code',
}

const NO_ACTION_WHY: Record<string, string> = { no_strategy_runs: 'no strategy runs yet' }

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
  }
  const field = /^(missing|invalid)_(.+)$/.exec(row.reason)
  if (field) return `${field[1] === 'missing' ? 'no' : 'bad'} ${FIELD_WORD[field[2]!] ?? field[2]!.replaceAll('_', ' ')}`
  return row.reason.replaceAll('_', ' ')
}

export type ResultTone = 'neutral' | 'warning' | 'destructive'

/** The Result column: a badge in words and tone, and why. */
export function resultOf(row: ReceiptRow): { badge: string; tone: ResultTone; why: string } {
  if (row.outcome === 'ignored') return { badge: 'Ignored', tone: 'warning', why: reasonWords(row) }
  if (row.outcome === 'rejected') return { badge: 'Rejected', tone: 'destructive', why: reasonWords(row) }
  if (!row.decision) return { badge: 'Accepted', tone: 'neutral', why: 'decision pending' }
  if (row.decision.action === 'no_action') return { badge: 'No action', tone: 'neutral', why: NO_ACTION_WHY[row.decision.reason] ?? row.decision.reason.replaceAll('_', ' ') }
  return { badge: row.decision.action.replaceAll('_', ' '), tone: 'neutral', why: row.decision.reason.replaceAll('_', ' ') }
}

/** One line for the status bar: "alert DEMO NIFTY Long, no action", "alert ignored, same candle again". */
export function eventLine(row: ReceiptRow): string {
  if (row.outcome === 'ignored') return row.reason === 'duplicate' ? 'alert ignored, same candle again' : `alert ignored, ${reasonWords(row)}`
  if (row.outcome === 'rejected') return `alert rejected, ${reasonWords(row)}`
  const what = ['alert', row.strategy, row.instrument, sideWord(row.side)].filter(Boolean).join(' ')
  return `${what}, ${row.decision ? resultOf(row).badge.toLowerCase() : 'deciding'}`
}
