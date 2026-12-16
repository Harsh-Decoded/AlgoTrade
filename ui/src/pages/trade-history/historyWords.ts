// Words for Trade history and its roll log (brief ALG-8b E1-E8; approved preview docs/design/screens/trade-history):
// what a run does now beside its results, how long a trade lasted, what made its P&L step by step, and a roll's legs
// and outcome. Times IST (addendum F.6); money and prices from the engine's decimal text, never through a float
// (standard 5.14).
import type { Tone } from '@/components/app/badges'
import { rupees, sideTitle, signedPoints, sumAmounts } from '@/components/app/runWords'
import type { RollOutcome, RollRow, RunResult, TradeDetail, TradeLeg, TradeRow, TradeStep } from '@/lib/engine/types'
import { fmtHm, fmtInt, fmtPrice, fmtShortDate, fmtStrike, fmtTime, istDay } from '@/lib/format'

/** How long a trade lasted (rule E4): "3 h 39 min", "45 min", "1 trading day", "4 trading days". */
export function lastedWords(lasted: TradeRow['lasted']): string {
  if (lasted.trading_days !== null) return `${fmtInt(lasted.trading_days)} trading ${lasted.trading_days === 1 ? 'day' : 'days'}`
  const hours = lasted.hours ?? 0
  const minutes = lasted.minutes ?? 0
  if (hours === 0) return minutes === 0 ? 'under a minute' : `${minutes} min`
  return `${hours} h ${minutes} min`
}

export const rollsWords = (rolls: number) => (rolls === 0 ? 'no roll' : rolls === 1 ? '1 roll' : `${fmtInt(rolls)} rolls`)

/** A moment of a trade: "Tue 15 Dec 09:15:04". */
export const tradeMoment = (at: string) => `${fmtShortDate(istDay(at))} ${fmtTime(at)}`

/** The day and month of an expiry: "15 Dec". */
const dayMonth = (day: string) => fmtShortDate(day).replace(/^\w+ /, '')

/** The weekday of a moment: "Thu". */
const weekday = (at: string) => fmtShortDate(istDay(at)).split(' ')[0] ?? ''

/** What a run's results card says under its P&L (rule E5): its open trade now, what it does, or when it stopped. */
export type ResultNow = { kind: 'open'; head: string; pnl: string | null; tail: string } | { kind: 'words'; text: string }

export function resultNow(result: RunResult, marketClosed: boolean): ResultNow {
  if (result.has_open_trade && result.open_trade !== null) {
    const side = sideTitle(result.open_direction)
    return { kind: 'open', head: `Open trade ${result.open_trade}${side ? `, ${side}` : ''}:`, pnl: result.open_pnl, tail: marketClosed ? 'at the close' : 'now' }
  }
  if (result.status === 'stopped') {
    const why = result.now_words.replace(/^Stopped(?: · )?/, '')
    const when = result.stopped_at ? ` ${fmtShortDate(istDay(result.stopped_at))}` : ''
    return { kind: 'words', text: `Stopped${when}${why ? ` · ${why}` : ''}` }
  }
  const now = result.now_words
  if (now === '' || now === 'Flat') return { kind: 'words', text: 'Holds nothing' }
  if (now.startsWith('Paused')) return { kind: 'words', text: `Holds nothing · ${now.replace(/^Paused · /, 'paused, ').replace(/^Paused/, 'paused')}` }
  return { kind: 'words', text: now }
}

/** How a trade began (rule E1): "Entered Long", "Reversed from Short", "Taken by Check positions". */
export function openedWords(openedBy: string, direction: 'long' | 'short'): string {
  if (openedBy === 'position_taken') return 'Taken by Check positions'
  if (openedBy === 'reverse') return `Reversed from ${direction === 'long' ? 'Short' : 'Long'}`
  return `Entered ${direction === 'long' ? 'Long' : 'Short'}`
}

/** "NIFTY 15 Dec 24150 CE" as a trade's steps write it: "CE 24150 15 Dec". */
export function legShort(contract: string): string {
  const m = /^.* (\d{1,2} [A-Z][a-z]{2}) (\S+) (CE|PE)$/.exec(contract)
  return m ? `${m[3]} ${m[2]} ${m[1]}` : contract
}

/** The option of a contract: "CE" or "PE". */
const optionOf = (contract: string) => /(CE|PE)$/.exec(contract)?.[1] ?? contract

/** "bought", "bought back" (a buy that squares off a sold line), "sold", "settled" (rule D2). */
function verbOf(leg: TradeLeg): string {
  switch (leg.side) {
    case 'bought':
      return leg.closes ? 'bought back' : 'bought'
    case 'sold':
      return 'sold'
    case 'settled_bought':
    case 'settled_sold':
      return 'settled'
  }
}

const QUOTE_WORDS = { ask: 'best ask', bid: 'best bid', expiry: 'intrinsic value' } as const

/**
 * A step's legs as one sentence: "CE 24150 15 Dec bought at 141.20 (best ask), PE sold at 124.65 (best bid)"; a leg in
 * the same strike and expiry as the one before it names only its option.
 */
export function dealsWords(legs: TradeLeg[]): string {
  return legs
    .map((leg, i) => {
      const before = legs[i - 1]
      const same = before !== undefined && legShort(before.contract).slice(3) === legShort(leg.contract).slice(3)
      return `${same ? optionOf(leg.contract) : legShort(leg.contract)} ${verbOf(leg)} at ${fmtPrice(leg.price)} (${QUOTE_WORDS[leg.quote]})`
    })
    .join(', ')
}

/** A step's quantity: "46 lots as 27 and 19", "77 lots", "1,755 units" while the lot size is not known. */
export function lotsPhrase(leg: TradeLeg | undefined): string | null {
  if (!leg) return null
  if (leg.lots === null) return `${fmtInt(leg.units)} units`
  const lots = `${fmtInt(leg.lots)} ${leg.lots === 1 ? 'lot' : 'lots'}`
  const each = leg.order_lots
  if (each.length < 2) return lots
  return `${lots} as ${each.slice(0, -1).map(fmtInt).join(', ')} and ${fmtInt(each.at(-1) ?? 0)}`
}

/** A signed amount for a sentence: "+₹3,63,434.50", "−₹34,534.50". */
const signed = (value: string) => (value.startsWith('-') ? `−${rupees(value.slice(1))}` : `+${rupees(value)}`)

/** One line of what made a trade's P&L (rule E6): its name, when, what happened, the facts under it and what it booked. */
export type StepLine = { key: string; when: string; main: string; facts: string[]; decisions: number[]; booked: string | null }

export function stepLine(step: TradeStep, trade: TradeDetail['trade']): StepLine {
  const spot = step.spot ? `spot ${fmtPrice(step.spot)}` : null
  const base = { decisions: step.decisions, booked: step.booked }
  const lots = lotsPhrase(step.legs[0])
  switch (step.kind) {
    case 'entry':
    case 'taken': {
      const margin = step.margin ? `margin ${rupees(step.margin)} needed` : null
      const main = `${openedWords(trade.opened_by, trade.direction)}: ${dealsWords(step.legs)}${lots ? `, ${lots}` : ''}`
      return { ...base, key: step.kind === 'entry' ? 'Entry' : 'Taken', when: tradeMoment(step.at), main, facts: [spot, margin].filter(isText), booked: isZero(step.booked) ? null : step.booked }
    }
    case 'hedge': {
      const bought = step.legs.find((leg) => leg.side === 'bought')
      const sold = step.legs.find((leg) => leg.side === 'sold' || leg.side === 'settled_sold')
      const what = legShort((bought ?? sold)?.contract ?? '')
      const deal = [bought && `bought at ${fmtPrice(bought.price)}`, sold ? `${sold.side === 'settled_sold' ? 'settled' : 'sold'} at ${fmtPrice(sold.price)}` : 'still held'].filter(isText).join(', ')
      const when = `${weekday(step.at)} ${fmtHm(step.at)} → ${sold ? `${weekday(step.until)} ${fmtHm(step.until)}` : 'held'}`
      const after = sold && trade.exited_at !== null && step.until > trade.exited_at ? 'sold after the trade ended; it protected this trade' : null
      return { ...base, key: `Hedge ${step.number ?? ''}`.trim(), when, main: `${what}: ${deal}`, facts: [after].filter(isText) }
    }
    case 'roll': {
      const closing = step.legs.filter((leg) => leg.closes)
      const opening = step.legs.filter((leg) => !leg.closes)
      const to = opening[0] ? /(\d{1,2} [A-Z][a-z]{2})/.exec(opening[0].contract)?.[1] : undefined
      const deals = [closing.length ? dealsWords(closing) : null, opening.length ? dealsWords(opening) : null].filter(isText).join('; ')
      const booked = sumAmounts(closing.map((leg) => leg.booked))
      const facts = [spot, booked !== null && closing.length ? `the expiring legs booked ${signed(booked)}` : null].filter(isText)
      return { ...base, key: 'Roll', when: tradeMoment(step.at), main: `${to ? `Rolled to ${to}` : 'Rolled'}: ${deals}`, facts }
    }
    case 'exit': {
      const each = step.legs.filter((leg) => !isZero(leg.booked)).map((leg) => `${optionOf(leg.contract)} ${signed(leg.booked)}`)
      return { ...base, key: 'Exit', when: tradeMoment(step.at), main: `${trade.exit_words ?? 'Squared off'}: ${dealsWords(step.legs)}`, facts: [spot, each.length ? each.join(', ') : null].filter(isText) }
    }
    case 'other':
      return { ...base, key: 'Other', when: tradeMoment(step.at), main: dealsWords(step.legs), facts: ['an order the records do not name'] }
  }
}

/** The last line of a trade's steps: its legs, hedges, rolls and points, and its P&L (rules E2, E4). */
export function tradeTotalWords(trade: TradeDetail['trade'], row: TradeRow): { key: string; when: string; parts: { label: string; value: string | null }[]; points: string } {
  const legs = sumAmounts([trade.booked, negate(trade.hedges_pnl)])
  const spots = row.entry_spot && row.exit_spot ? ` (spot ${fmtPrice(row.entry_spot)} to ${fmtPrice(row.exit_spot)})` : ''
  return {
    key: `Trade ${trade.number}`,
    when: lastedWords(row.lasted),
    parts: [
      { label: 'legs', value: legs },
      { label: 'hedges', value: trade.hedges_pnl },
    ],
    points: `${rollsWords(row.rolls)}${row.points !== null ? ` · points ${signedPoints(row.points).text}${spots}` : ''}`,
  }
}

const isText = (v: string | null | undefined | false): v is string => typeof v === 'string' && v !== ''
export const isZero = (value: string) => /^-?[0.]+$/.test(value)
const negate = (value: string) => (value.startsWith('-') ? value.slice(1) : `-${value}`)

/** Two amounts equal to the paisa, compared on their text (standard 5.14). */
export const sameAmount = (a: string, b: string) => isZero(sumAmounts([a, negate(b)]) ?? '1')

/** A roll's outcome badge and the line under it (rule E7). */
export function rollOutcomeWords(outcome: RollOutcome, trade: number | null): { tone: Tone; word: string; sub: string } {
  switch (outcome) {
    case 'rolled':
      return { tone: 'success', word: 'Rolled', sub: 'both new legs held' }
    case 'rolled_at_next_message':
      return { tone: 'success', word: 'Rolled at the next message', sub: 'a row of its own' }
    case 'not_rolled_no_prices':
      return { tone: 'warning', word: 'Not rolled: no fresh prices', sub: 'alert sent; tried again at the run’s next message' }
    case 'not_rolled_margin_short':
      return { tone: 'destructive', word: 'Not rolled: margin short', sub: 'the run paused; the legs settle at 15:30 if nothing closes them' }
    case 'not_rolled_margin_not_checked':
      return { tone: 'destructive', word: 'Not rolled: margin not checked', sub: 'the run paused; the legs settle at 15:30 if nothing closes them' }
    case 'squared_off_rolls_stopped':
      return { tone: 'neutral', word: 'Squared off: rolls were stopped', sub: trade === null ? 'the trade ends here' : `trade ${trade} ends here and moves to Finished trades` }
    case 'not_completed':
      return { tone: 'destructive', word: 'Roll not completed', sub: 'a leg failed; see the run’s event log' }
    case 'under_way':
      return { tone: 'warning', word: 'Under way', sub: 'orders out' }
  }
}

/** The roll log's from and to cells (rule E7): the legs, what was done with them, and why not when nothing was. */
export type RollCell = { main: string; subs: string[]; booked: string | null }

export function rollFrom(row: RollRow): RollCell {
  const from = row.from
  if (!from) return { main: '—', subs: [], booked: null }
  const main = `${dayMonth(from.expiry)} ${fmtStrike(from.strike)}`
  if (from.call_price === null || from.put_price === null) return { main, subs: [row.outcome === 'under_way' ? 'orders out' : 'kept: no order sent'], booked: null }
  const call = fmtPrice(from.call_price)
  const put = fmtPrice(from.put_price)
  const subs = [row.direction === 'short' ? `CE bought back ${call}, PE sold ${put}` : `CE sold ${call}, PE bought back ${put}`]
  return { main, subs, booked: from.booked }
}

export function rollTo(row: RollRow): RollCell {
  if (row.outcome === 'squared_off_rolls_stopped') return { main: '—', subs: ['rolls stopped with Stop new orders'], booked: null }
  const to = row.to
  const why = whyNotRolled(row)
  if (!to) return { main: '—', subs: why ? [why] : [], booked: null }
  const main = `${dayMonth(to.expiry)} ${fmtStrike(to.strike)}`
  const subs: string[] = []
  if (to.call_price !== null && to.put_price !== null) {
    const call = fmtPrice(to.call_price)
    const put = fmtPrice(to.put_price)
    subs.push(row.direction === 'short' ? `CE sold ${call}, PE bought ${put}` : `CE bought ${call}, PE sold ${put}`)
  }
  if (why) subs.push(why)
  else if (to.chosen_call !== null && to.chosen_put !== null) {
    const difference = to.difference !== null ? `, difference ${fmtPrice(to.difference)}` : ''
    subs.push(`chosen again: CE ${fmtPrice(to.chosen_call)}, PE ${fmtPrice(to.chosen_put)}${difference}`)
  }
  return { main, subs, booked: null }
}

function whyNotRolled(row: RollRow): string | null {
  switch (row.outcome) {
    case 'not_rolled_no_prices':
      return row.detail ?? 'no strike had fresh prices within 10 s'
    case 'not_rolled_margin_short':
      return row.missing ? `margin short by ${rupees(row.missing)}` : 'margin short'
    case 'not_rolled_margin_not_checked':
      return row.detail ?? 'the broker’s margin calculator did not answer'
    default:
      return null
  }
}

/** "D-5459 · timer": what made a roll time action. */
export const triggerWord = (trigger: string | null) => (trigger === null ? null : trigger.replace(/_/g, ' '))
