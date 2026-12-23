// Words for Trade history and its roll log (brief ALG-8b E1-E8; part 9b E1-E5; approved previews
// docs/design/screens/trade-history): what a run does now beside its results, how long a trade lasted, what made its P&L
// step by step (a live leg with its orders, tries and the broker's order and trade numbers), and a roll's legs and
// outcome (a live roll an order stopped, with that order). Times IST (addendum F.6); money and prices from the engine's
// decimal text, never through a float (standard 5.14).
import type { Tone } from '@/components/app/badges'
import { rupees, sideTitle, signedPoints, sumAmounts } from '@/components/app/runWords'
import type { FailedOrder, LegOrder, RollRow, RollSide, RunResult, TradeDetail, TradeLeg, TradeRow, TradeStep } from '@/lib/engine/types'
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

const QUOTE_WORDS = { ask: 'best ask', bid: 'best bid', expiry: 'intrinsic value', taken: 'taken from the broker' } as const

/** "trade 3308927", "trades 3402117 and 3402119": the broker's executions of an order. */
function tradeNumbersWords(numbers: string[]): string | null {
  if (numbers.length === 0) return null
  if (numbers.length === 1) return `trade ${numbers[0]}`
  return `trades ${numbers.slice(0, -1).join(', ')} and ${numbers.at(-1)}`
}

/**
 * A live leg's order (9b E4): "limit 184.30 from the best ask 182.45 + 1%, try 1 of 3, broker order 2190766863, trade
 * 3308927", or "market, try 3 of 3, …". A buy's limit comes from the best ask, a sell's from the best bid.
 */
export function legOrderWords(order: LegOrder, bought: boolean): string {
  const price =
    order.order_type === 'limit' && order.limit_price !== null
      ? `limit ${fmtPrice(order.limit_price)}${order.best_price !== null ? ` from the best ${bought ? 'ask' : 'bid'} ${fmtPrice(order.best_price)}${order.room_percent !== null ? ` ${bought ? '+' : '−'} ${order.room_percent}%` : ''}` : ''}`
      : 'market'
  const broker = order.broker_order_id ? `broker order ${order.broker_order_id}` : null
  return [price, `try ${fmtInt(order.try_number)} of ${fmtInt(order.tries_at_most)}`, broker, tradeNumbersWords(order.trade_numbers)].filter(isText).join(', ')
}

/** Where a leg's price came from: a paper quote, the live leg's orders (9b E4), or a position taken from the broker. */
function sourceWords(leg: TradeLeg): string {
  if (leg.quote !== 'execution') return QUOTE_WORDS[leg.quote]
  if (leg.orders.length === 0) return 'the broker’s execution'
  const bought = leg.side === 'bought' || leg.side === 'settled_bought'
  return leg.orders.map((order) => legOrderWords(order, bought)).join('; ')
}

/**
 * A step's legs as one sentence: "CE 24150 15 Dec bought at 141.20 (best ask), PE sold at 124.65 (best bid)"; a leg in
 * the same strike and expiry as the one before it names only its option. A live leg names its orders instead of a quote.
 */
export function dealsWords(legs: TradeLeg[]): string {
  return legs
    .map((leg, i) => {
      const before = legs[i - 1]
      const same = before !== undefined && legShort(before.contract).slice(3) === legShort(leg.contract).slice(3)
      return `${same ? optionOf(leg.contract) : legShort(leg.contract)} ${verbOf(leg)} at ${fmtPrice(leg.price)} (${sourceWords(leg)})`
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
      // 9b E4: a live opening's margin is the broker's, with what it had available
      const margin = step.margin
        ? step.margin_available !== null
          ? `margin at the broker: ${rupees(step.margin)} needed, ${rupees(step.margin_available)} available`
          : `margin ${rupees(step.margin)} needed`
        : step.margin_not_known && 'margin not known'
      const main = `${openedWords(trade.opened_by, trade.direction)}: ${dealsWords(step.legs)}${lots ? `, ${lots}` : ''}`
      return { ...base, key: step.kind === 'entry' ? 'Entry' : 'Taken', when: tradeMoment(step.at), main, facts: [spot, margin].filter(isText), booked: isZero(step.booked) ? null : step.booked }
    }
    case 'hedge': {
      const bought = step.legs.find((leg) => leg.side === 'bought')
      const sold = step.legs.find((leg) => leg.side === 'sold' || leg.side === 'settled_sold')
      const what = legShort((bought ?? sold)?.contract ?? '')
      // a live hedge's orders follow each price (9b E4)
      const orders = (leg: TradeLeg) => (leg.quote === 'execution' ? ` (${sourceWords(leg)})` : '')
      const deal = [bought && `bought at ${fmtPrice(bought.price)}${orders(bought)}`, sold ? `${sold.side === 'settled_sold' ? 'settled' : 'sold'} at ${fmtPrice(sold.price)}${orders(sold)}` : 'still held'].filter(isText).join(', ')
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

/**
 * The last line of a trade's steps: its legs, hedges, rolls and points, and its P&L (rules E2, E4); a live trade's says
 * where its charges are (9b A6).
 */
export function tradeTotalWords(trade: TradeDetail['trade'], row: TradeRow): { key: string; when: string; parts: { label: string; value: string | null }[]; points: string } {
  const legs = sumAmounts([trade.booked, negate(trade.hedges_pnl)])
  const spots = row.entry_spot && row.exit_spot ? ` (spot ${fmtPrice(row.entry_spot)} to ${fmtPrice(row.exit_spot)})` : ''
  const charges = trade.mode === 'live' ? ' · before charges: the broker’s contract note shows them' : ''
  const hedged = row.hedges > 0
  return {
    key: `Trade ${trade.number}`,
    when: lastedWords(row.lasted),
    parts: [{ label: 'legs', value: legs }, ...(hedged ? [{ label: 'hedges', value: trade.hedges_pnl }] : [])],
    points: `${hedged ? '' : 'no hedge · '}${rollsWords(row.rolls)}${row.points !== null ? ` · points ${signedPoints(row.points).text}${spots}` : ''}${charges}`,
  }
}

const isText = (v: string | null | undefined | false): v is string => typeof v === 'string' && v !== ''
export const isZero = (value: string) => /^-?[0.]+$/.test(value)
const negate = (value: string) => (value.startsWith('-') ? value.slice(1) : `-${value}`)

/** Two amounts equal to the paisa, compared on their text (standard 5.14). */
export const sameAmount = (a: string, b: string) => isZero(sumAmounts([a, negate(b)]) ?? '1')

/** 9b E5: the order that stopped a live roll, and what the broker said: "broker order 2190955107: “Rejected: risk check”". */
export function failedOrderWords(order: FailedOrder): string {
  const what = `the ${order.leg} ${order.side === 'buy' ? 'buy' : 'sale'}`
  const broker = order.broker_order_id ? `broker order ${order.broker_order_id}` : what
  switch (order.state) {
    case 'rejected':
      return order.detail ? `${broker}: “${order.detail}”` : `${broker}: rejected`
    case 'not_found':
      return `${what}: not at the broker by its tag`
    case 'not_sent':
      return `${what} was not sent${order.detail ? `: ${order.detail}` : ''}`
    default:
      return order.detail ? `${broker}: “${order.detail}”` : `${broker}: not filled after try ${fmtInt(order.try_number)} of ${fmtInt(order.tries_at_most)}`
  }
}

/** The expiring leg a live roll left held when its other leg closed (9b E5): "22 Dec PE". */
function legLeftHeld(from: RollRow['from']): string | null {
  if (!from || (from.call_price === null) === (from.put_price === null)) return null
  return `${dayMonth(from.expiry)} ${from.call_price === null ? 'CE' : 'PE'}`
}

/** A roll's outcome badge and the line under it (rule E7; a live roll an order stopped, 9b E5). */
export function rollOutcomeWords(row: Pick<RollRow, 'outcome' | 'trade' | 'failed_order' | 'from'>): { tone: Tone; word: string; sub: string } {
  const { outcome, trade } = row
  if (outcome === 'not_completed' && row.failed_order) {
    // brief ALG-9 C6, C7: a closing order that fails makes the run need attention, an opening one pauses it (its lone
    // leg squared off); either way with what it holds, and an alert says so
    const held = legLeftHeld(row.from)
    const run = row.failed_order.closing ? 'the run needs attention' : 'the run paused'
    return { tone: 'destructive', word: 'Not completed: an order failed', sub: `${failedOrderWords(row.failed_order)} · ${run}${held ? `, holding the ${held}, which expires today` : ''} · alert` }
  }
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
export type RollCell = { main: string; subs: string[]; booked: string | null; bookedOn?: string }

type LegVerb = 'bought' | 'bought back' | 'sold'
const ORDER_NOUN: Record<LegVerb, string> = { bought: 'buy', 'bought back': 'buy back', sold: 'sale' }

/** What became of a live roll's order that did not fill (9b E5). */
function failedVerb(order: FailedOrder | null): string {
  switch (order?.state) {
    case 'rejected':
      return 'was rejected'
    case 'cancelled':
      return 'was not filled'
    case 'not_found':
      return 'was not found at the broker'
    case 'not_sent':
      return 'was not sent'
    default:
      return 'failed'
  }
}

/**
 * A roll's two legs: "CE sold 60.85, PE bought back 1.10"; one done and the other not (9b E5: a live order failed, or
 * it is still out): "CE bought back 149.60; the PE sale was rejected". Null when neither was done.
 */
function legsWords(row: RollRow, side: RollSide, verbs: { call: LegVerb; put: LegVerb }): string | null {
  const call = side.call_price !== null ? `CE ${verbs.call} ${fmtPrice(side.call_price)}` : null
  const put = side.put_price !== null ? `PE ${verbs.put} ${fmtPrice(side.put_price)}` : null
  if (call && put) return `${call}, ${put}`
  if (!call && !put) return null
  const missing = call ? `the PE ${ORDER_NOUN[verbs.put]}` : `the CE ${ORDER_NOUN[verbs.call]}`
  return `${call ?? put}; ${missing} ${row.outcome === 'under_way' ? 'is out' : failedVerb(row.failed_order)}`
}

export function rollFrom(row: RollRow): RollCell {
  const from = row.from
  if (!from) return { main: '—', subs: [], booked: null }
  const main = `${dayMonth(from.expiry)} ${fmtStrike(from.strike)}`
  const short = row.direction === 'short'
  const legs = legsWords(row, from, short ? { call: 'bought back', put: 'sold' } : { call: 'sold', put: 'bought back' })
  if (legs === null) return { main, subs: [row.outcome === 'under_way' ? 'orders out' : 'kept: no order sent'], booked: null }
  // one leg closed: what it booked is that leg's alone
  const one = (from.call_price === null) !== (from.put_price === null)
  return { main, subs: [legs], booked: from.booked, ...(one ? { bookedOn: `on the ${from.call_price !== null ? 'CE' : 'PE'}` } : {}) }
}

export function rollTo(row: RollRow): RollCell {
  if (row.outcome === 'squared_off_rolls_stopped') return { main: '—', subs: ['rolls stopped with Stop new orders'], booked: null }
  const to = row.to
  const why = whyNotRolled(row)
  if (!to) return { main: '—', subs: why ? [why] : [], booked: null }
  const main = `${dayMonth(to.expiry)} ${fmtStrike(to.strike)}`
  const legs = legsWords(row, to, row.direction === 'short' ? { call: 'sold', put: 'bought' } : { call: 'bought', put: 'sold' })
  // 9b E5: the order that failed stopped the roll before anything opened
  if (row.outcome === 'not_completed' && legs === null) return { main, subs: ['nothing opened'], booked: null }
  const subs = legs ? [legs] : []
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
      return row.detail ?? 'the broker gave no margin figure'
    default:
      return null
  }
}

/** "D-5459 · timer": what made a roll time action. */
export const triggerWord = (trigger: string | null) => (trigger === null ? null : trigger.replace(/_/g, ' '))
