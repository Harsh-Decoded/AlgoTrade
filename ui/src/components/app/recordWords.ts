// Words for the records screens (brief ALG-8b; part 9b, decision 0039; approved previews docs/design/screens/positions
// and orders-and-trades): how long something took, an order's status (paper, or live as the broker answered), the order
// and its try, a fill's side and the quote it used, a decision's facts and a position's notes; Trade history's own words
// are in pages/trade-history/historyWords.ts. Times IST (addendum F.6); money and prices from the engine's decimal text,
// never through a float (standard 5.14).
import type { Tone } from './badges'
import type { LightTone } from './lights'
import { heldDirection, rupees, signedUnits } from './runWords'
import type { BrokerMatchView, ContractMatch, DecisionView, FillQuote, FillSide, LastMatch, LiveOrderView, MarketDataStatus, NotSent, OrdersSummary, PositionLine, RunCard, RunOrderRow, TradingMode } from '@/lib/engine/types'
import { decisionRef } from '@/lib/engine/words'
import { fmtClockMs, fmtHm, fmtInt, fmtPrice, fmtShortDate, fmtStrike, fmtTime, istDay, toMs } from '@/lib/format'

/** The latency target from the message or timer to the order being sent (rule C3; plan p.19). */
export const LATENCY_TARGET_US = 500_000

/** A fill this long after sending counts as at once; a longer one says how long it waited for a price (rule C2). */
const WAITED_SHOWN_MS = 100

/** "<1 ms", "230 ms", "4.25 s", "10.34 s": a second or more to the hundredth, half up (1,105 ms is "1.11 s"). */
export function elapsedWords(ms: number): string {
  if (ms < 1) return '<1 ms'
  if (ms < 999.5) return `${fmtInt(Math.round(ms))} ms`
  // whole hundredths first: toFixed on the float would write 1.105 as "1.10"
  return `${(Math.round(ms / 10) / 100).toFixed(2)} s`
}

/** A latency stored in microseconds, as the previews write it. */
export const latencyWords = (us: number) => elapsedWords(us / 1000)

export const isSlow = (us: number) => us > LATENCY_TARGET_US

/** "1 of 2": the child order of the decision's step (rule C1). */
export const childWords = (row: Pick<RunOrderRow, 'child' | 'children'>) => `${row.child} of ${row.children}`

/** The line under the child (rule C1; 9b C1): a live order's try, "try 2 of 3"; a paper order's second try. */
export function tryWords(row: Pick<RunOrderRow, 'attempt' | 'live'>): { text: string; strong: boolean } | null {
  if (row.live) return { text: `try ${fmtInt(row.attempt)} of ${fmtInt(row.live.tries_at_most)}`, strong: false }
  if (row.attempt > 1) return { text: row.attempt === 2 ? '2nd try' : `try ${row.attempt}`, strong: true }
  return null
}

/** An order's side as the plan writes it. */
export const orderSideWord = (side: RunOrderRow['side']) => (side === 'buy' ? 'Buy' : 'Sell')

/** The price a paper order fills at (Q-16): a buy at the best ask, a sell at the best bid. */
export const priceSource = (side: RunOrderRow['side']) => (side === 'buy' ? 'best ask' : 'best bid')

/** The parts that are there, with " · " between them. */
const dotted = (...parts: (string | null | undefined)[]) => parts.filter((p): p is string => !!p).join(' · ')

/** "broker 2190766863", the broker's order number as the rows write it. */
const brokerNumber = (live: LiveOrderView) => (live.broker_order_id ? `broker ${live.broker_order_id}` : null)

/** "broker 2190766871: “Rejected: risk check”": the broker's number and its own words, when it gave them. */
const brokerSaid = (live: LiveOrderView) => {
  const words = live.detail ? `“${live.detail}”` : null
  const number = brokerNumber(live)
  return number && words ? `${number}: ${words}` : (number ?? words)
}

/** An order's status badge and its line under it (rule C2; a live order's in the broker's terms, 9b C2). */
export function orderStatus(row: RunOrderRow): { tone: Tone; word: string; sub: string } {
  if (row.live) return liveStatus(row, row.live)
  const quote = row.side === 'buy' ? 'ask' : 'bid'
  switch (row.status) {
    case 'filled': {
      const waited = row.waited_ms !== null && row.waited_ms >= WAITED_SHOWN_MS ? ` · waited ${(row.waited_ms / 1000).toFixed(2)} s for ${quote === 'ask' ? 'an ask' : 'a bid'}` : ''
      return { tone: 'success', word: 'Filled', sub: `${fmtClockMs(row.filled_at)}${waited}` }
    }
    case 'open':
      return { tone: 'warning', word: 'Open', sub: `waiting for ${quote === 'ask' ? 'an ask' : 'a bid'}${row.check_at ? ` · fill check ${fmtTime(row.check_at)}` : ''}` }
    case 'not_filled':
      return { tone: 'destructive', word: 'Not filled', sub: `no ${quote} · cancelled at its 10 s check` }
    default:
      return { tone: 'neutral', word: 'Cancelled', sub: `the app stopped${row.cancelled_at ? ` · cancelled ${fmtTime(row.cancelled_at)}` : ''}` }
  }
}

/**
 * 9b C2: a live order as the broker answered it. Open names its check (and the lots filled so far); Part-filled and
 * Not filled say the rest was cancelled at its check, which sends the next try as its own row; Cancelled and Rejected
 * carry the broker's own words; an order with no answer is looked up by its tag.
 */
function liveStatus(row: RunOrderRow, live: LiveOrderView): { tone: Tone; word: string; sub: string } {
  const broker = brokerNumber(live)
  const lots = `${fmtInt(live.filled_lots)} of ${fmtInt(row.lots)} lots`
  const atCheck = (what: string) => (row.cancelled_at ? `${what} at its check, ${fmtClockMs(row.cancelled_at)}` : `${what} at its check`)
  switch (row.status) {
    case 'sent':
      return { tone: 'warning', word: 'Sent', sub: 'waiting for the broker’s answer' }
    case 'open': {
      if (live.state === 'outcome_unknown') return { tone: 'warning', word: 'No answer', sub: 'looking it up at the broker by its tag' }
      const found = live.state === 'found' ? 'found by its tag' : null
      const next = live.state === 'cancel_sent' ? 'cancelling at its check' : row.check_at ? `check at ${fmtTime(row.check_at)}` : null
      return { tone: 'warning', word: 'Open', sub: dotted(live.filled_lots > 0 ? `${lots} filled` : 'at the broker', broker, found, next) }
    }
    case 'filled':
      return { tone: 'success', word: 'Filled', sub: broker ?? '' }
    case 'part_filled':
      return { tone: 'warning', word: 'Part-filled', sub: dotted(lots, broker, atCheck('the rest cancelled')) }
    case 'not_filled':
      return { tone: 'destructive', word: 'Not filled', sub: dotted(broker, atCheck('cancelled')) }
    case 'cancelled':
      return { tone: 'neutral', word: 'Cancelled', sub: dotted(live.filled_lots > 0 ? `${lots} filled` : null, live.detail ? brokerSaid(live) : dotted(broker, 'by the exchange or the broker')) }
    case 'rejected':
      return { tone: 'destructive', word: 'Rejected', sub: dotted(brokerSaid(live), 'never sent again') }
    case 'not_found':
      return { tone: 'destructive', word: 'Not found', sub: 'no answer, and not at the broker by its tag · the run needs attention' }
    case 'not_sent':
      return { tone: 'destructive', word: 'Not sent', sub: live.detail ?? 'it did not go to the broker' }
  }
}

/** Whether an order's row is red: nothing filled and it will not (rule C2; 9b C2). */
export const isFailedOrder = (row: Pick<RunOrderRow, 'status'>) => row.status === 'not_filled' || row.status === 'rejected' || row.status === 'not_found' || row.status === 'not_sent'

/**
 * The order column (9b C1): a live order's type and price, with where a limit came from ("best ask 182.45 + 1%") or
 * what a market order followed ("after 2 limit tries"; only rows stored before ALG-23 have one); a paper order at the
 * best ask or bid of the paper ledger.
 */
export function orderTypeWords(row: Pick<RunOrderRow, 'side' | 'attempt' | 'live'>): { main: string; price: string | null; sub: string } {
  const quote = row.side === 'buy' ? 'ask' : 'bid'
  const live = row.live
  if (!live) return { main: `At the best ${quote}`, price: null, sub: 'paper ledger' }
  if (live.order_type === 'limit') {
    const room = live.room_percent !== null ? ` ${row.side === 'buy' ? '+' : '−'} ${live.room_percent}%` : ''
    return { main: 'Limit', price: live.limit_price, sub: live.best_price !== null ? `best ${quote} ${fmtPrice(live.best_price)}${room}` : '' }
  }
  const limits = live.limit_tries_before
  const earlier = row.attempt - 1
  const after = limits > 0 ? `after ${fmtInt(limits)} limit ${limits === 1 ? 'try' : 'tries'}` : earlier > 0 ? `after ${fmtInt(earlier)} market ${earlier === 1 ? 'try' : 'tries'}` : ''
  return { main: 'Market', price: null, sub: after }
}

/** Under a filled price (9b C1): a live order's fill time, or how many executions made it; paper says nothing more. */
export function filledPriceSub(row: Pick<RunOrderRow, 'filled_at' | 'live'>): string | null {
  if (!row.live) return null
  if (row.live.executions > 1) return `${fmtInt(row.live.executions)} executions`
  return row.filled_at ? `at ${fmtClockMs(row.filled_at)}` : null
}

/** Under the latency (rule C3; 9b C4): why a slow order went when it did, and a live order's answer time. */
export function latencySub(row: Pick<RunOrderRow, 'latency_us' | 'latency_why' | 'live'>): string | null {
  const why = isSlow(row.latency_us) ? row.latency_why : null
  const answered = row.live && row.live.answered_us !== null ? `broker ${latencyWords(row.live.answered_us)}` : null
  return dotted(why, answered) || null
}

/** 9b C3: what follows the number of orders in the summary: "orders: 2 live, 5 paper", "orders, all live". */
export function ordersAfterCount(summary: Pick<OrdersSummary, 'orders' | 'live'>): string {
  const { orders, live } = summary
  const noun = orders === 1 ? 'order' : 'orders'
  if (orders === 0) return noun
  if (live === orders) return `${noun}, ${orders === 1 ? 'live' : 'all live'}`
  if (live === 0) return `${noun}, ${orders === 1 ? 'paper' : 'all paper'}`
  return `${noun}: ${fmtInt(live)} live, ${fmtInt(orders - live)} paper`
}

/** The leg an order was for, as the slowest order is named: "D-6120’s put". */
export const LEG_WORD: Record<'call' | 'put' | 'hedge', string> = { call: 'call', put: 'put', hedge: 'hedge' }

/** A fill's side: Bought and Sold in their colours; a settlement at expiry says which way (rule D2). */
export function fillSideWords(side: FillSide): { word: string; tone: 'buy' | 'sell' | 'settled' } {
  switch (side) {
    case 'bought':
      return { word: 'Bought', tone: 'buy' }
    case 'sold':
      return { word: 'Sold', tone: 'sell' }
    case 'settled_bought':
      return { word: 'Settled (bought back)', tone: 'settled' }
    case 'settled_sold':
      return { word: 'Settled (sold)', tone: 'settled' }
  }
}

/**
 * The quote a fill used and its time; a settlement's intrinsic value and the spot it came from (rules D1, D2); a live
 * execution's trade number at the broker; a position taken by Check positions (9b D1, D2).
 */
export function quoteWords(row: { quote: FillQuote; quote_at: string | null; spot: string | null; trade_number?: string | null }): { main: string; sub: string } {
  switch (row.quote) {
    case 'expiry':
      return { main: 'intrinsic value', sub: row.spot ? `from spot ${fmtPrice(row.spot)}` : 'at expiry' }
    case 'execution':
      return { main: row.trade_number ? `Trade ${row.trade_number}` : 'Trade', sub: 'the broker’s execution' }
    case 'taken':
      return { main: 'Taken from the broker', sub: 'by Check positions' }
    default:
      return { main: row.quote === 'ask' ? 'best ask' : 'best bid', sub: row.quote_at ? fmtClockMs(row.quote_at) : 'quote time not kept' }
  }
}

const TRIGGER_WORDS: Record<string, string> = {
  message: 'on a message',
  timer: 'by its timer',
  owner: 'by you',
  start_up: 'at start-up',
  match: 'at the minute match',
}

/** What a picked decision did (rule A6), one fact to a piece, as the summary line shows them. */
export function decisionFacts(d: DecisionView): string[] {
  const facts = [`Showing ${decisionRef(d.decision_id)} only: ${d.run_label}, ${d.what.charAt(0).toLowerCase()}${d.what.slice(1)} ${TRIGGER_WORDS[d.trigger] ?? d.trigger.replace(/_/g, ' ')} at ${fmtTime(d.decided_at)}`]
  if (d.prepared_ms !== null && d.prepared_ms >= WAITED_SHOWN_MS) facts.push(`waited ${(d.prepared_ms / 1000).toFixed(2)} s for fresh prices and the margin check`)
  if (d.strike !== null) {
    const expiry = d.expiry ? `, ${fmtShortDate(d.expiry).replace(/^\w+ /, '')}` : ''
    const prices = d.call_price !== null && d.put_price !== null ? `, CE ${fmtPrice(d.call_price)} and PE ${fmtPrice(d.put_price)}` : ''
    const difference = d.difference !== null ? `, difference ${fmtPrice(d.difference)}` : ''
    facts.push(`strike ${fmtStrike(d.strike)}${expiry}${prices}${difference}`)
  }
  if (d.margin_required !== null) {
    const available = d.margin_available !== null ? `; ${rupees(d.margin_available)} available` : ''
    const freed = d.margin_freed !== null && !/^[0.]+$/.test(d.margin_freed) ? ` + ${rupees(d.margin_freed)} the closing legs free` : ''
    facts.push(`margin ${rupees(d.margin_required)} needed${available}${freed}`)
  } else if (d.margin_not_known) {
    facts.push('margin not known')
  }
  facts.push(d.orders === 0 ? 'no order' : `${fmtInt(d.orders)} ${d.orders === 1 ? 'order' : 'orders'}, ${d.filled === d.orders ? (d.orders === 1 ? 'filled' : 'all filled') : `${fmtInt(d.filled)} filled`}`)
  return facts
}

/** An opening that sent no order (rule C4): its badge and why. */
export function notSentWords(row: NotSent): { tone: Tone; word: string; why: string; missing: string | null; after: string } {
  switch (row.outcome) {
    case 'margin_short': {
      const needed = row.margin_required ? `${rupees(row.margin_required)} needed` : 'margin needed'
      // 9b C5: a live run's figures are the broker's
      const available = row.margin_available ? `, ${rupees(row.margin_available)} available${row.mode === 'live' ? ' at the broker' : ''}` : ''
      const freed = row.margin_freed && !/^[0.]+$/.test(row.margin_freed) ? ` + ${rupees(row.margin_freed)} freed` : ''
      return { tone: 'destructive', word: 'Margin short', why: `${needed}${available}${freed}`, missing: row.missing ? `${rupees(row.missing)} missing` : null, after: 'the run paused' }
    }
    case 'margin_not_checked':
      return { tone: 'destructive', word: 'Margin not checked', why: row.detail ?? 'the broker gave no margin figure', missing: null, after: 'the run paused' }
    default: {
      // From 15:30 no message comes that day: the last one is matched at the next open (brief ALG-24 N9).
      const after = fmtHm(row.at) < '15:30' ? 'the next message tries again' : 'it tries again at 09:15'
      return { tone: 'warning', word: 'Nothing sent', why: row.detail ?? 'no strike had fresh prices within 10 s', missing: null, after }
    }
  }
}

// ---- Positions (rules B1 to B6)

/** The day and month of a contract's expiry, "15 Dec". */
const dayMonth = (day: string) => fmtShortDate(day).replace(/^\w+ /, '')

/** A run's state over its lines (rules B3, B5; addendum F.7): held since when, waiting in words, or why not. */
export function groupState(card: RunCard, today: string): { tone: LightTone; word: string } {
  // 9b B4: a live run the broker's positions differ from says so in a few words; the banner says the rest
  if (card.state === 'needs_attention') return { tone: 'bad', word: card.attention?.code === 'broker_differs' ? 'Needs attention: differs from the broker' : card.light.words }
  if (card.preparing) return { tone: 'warn', word: card.light.words }
  if (card.operation !== null) return { tone: 'warn', word: card.state_words }
  if (card.light.tone === 'error') return { tone: 'bad', word: card.light.short }
  if (card.light.tone === 'warn') return { tone: 'warn', word: card.light.short }
  const direction = heldDirection(card)
  if (direction && card.money.trade_entered_at) {
    const at = card.money.trade_entered_at
    const since = istDay(at) === today ? fmtTime(at) : `${fmtShortDate(istDay(at))} ${fmtHm(at)}`
    return { tone: 'ok', word: `${direction} since ${since}` }
  }
  return { tone: lightToneOf(card.light.tone), word: card.light.words }
}

const lightToneOf = (tone: RunCard['light']['tone']): LightTone => (tone === 'error' ? 'bad' : tone)

/**
 * The line under a run's name: "ADC TF · 77 lots · trade 4", "… · D-5092" while its orders are out, "… · holds nothing";
 * a live run holding adds where its legs are: "… · trade 1 · CLIENT-04 at the broker" (9b B1).
 */
export function groupSub(card: RunCard): string {
  const lots = `${card.strategy_name} · ${fmtInt(card.lots)} ${card.lots === 1 ? 'lot' : 'lots'}`
  const trade = card.money.trade_number !== null ? ` · trade ${card.money.trade_number}` : ''
  const atBroker = card.mode === 'live' ? ` · ${card.account_name} at the broker` : ''
  if (card.state === 'needs_attention') return card.mode === 'live' ? `${lots}${trade}${atBroker}` : lots
  if ((card.operation !== null || card.preparing) && card.decision_id !== null) return `${lots} · ${decisionRef(card.decision_id)}`
  if (card.positions.length === 0) return `${lots} · holds nothing`
  return `${lots}${trade}${atBroker}`
}

/** A hedge kept from a trade that has ended (rule B4): the trade it belongs to, or null. */
export function hedgeOfEndedTrade(card: RunCard, line: PositionLine): number | null {
  if (line.kind !== 'hedge' || line.trade === null) return null
  return line.trade !== card.money.trade_number ? line.trade : null
}

/** The leg column: "Call leg", "Hedge · trade 3" for last night's hedge of an ended trade, "Not in the record". */
export function legName(card: RunCard, line: PositionLine): string {
  const ended = hedgeOfEndedTrade(card, line)
  if (ended !== null) return `Hedge · trade ${ended}`
  return { call_leg: 'Call leg', put_leg: 'Put leg', hedge: 'Hedge', other: 'Not in the record' }[line.kind]
}

/** The hedge row of a run holding legs without one: "None now · bought at 15:15 (PE about 3% below spot, 22 Dec)". */
export function noHedgeLine(card: RunCard): string {
  if (!card.settings.hedge_on) return 'Off'
  const buy = card.schedule.find((a) => a.run_id === card.run_id && a.kind === 'hedge_buy')
  const what = buy ? /^Buy hedge: (.*?)(?:, [\d,]+ lots?)?$/.exec(buy.what)?.[1] : undefined
  return `None now · bought at ${card.settings.hedge_buy_at}${what ? ` (${what})` : ''}`
}

/**
 * The notes under a run's lines (rules B3, B4, B6): last night's hedge and when it is sold, the legs of a contract
 * that expires today and what happens to them, the orders a leg waits for. Each in the preview's words.
 */
export type PositionNote = {
  kind: 'roll' | 'hedge' | 'waiting' | 'missing' | 'other'
  /** the row it follows: a waiting line (its instrument), the hedge, or the run's last row */
  after: number | 'hedge' | 'group'
  text: string
}

export function positionNotes(card: RunCard, today: string, orders: RunOrderRow[]): PositionNote[] {
  const notes: PositionNote[] = []
  const held = card.positions.filter((p) => !p.waiting && !p.missing)
  const expiring = held.find((p) => (p.kind === 'call_leg' || p.kind === 'put_leg') && p.expiry === today)
  for (const line of card.positions.filter((p) => p.waiting)) {
    const mine = orders.filter((o) => o.run_id === card.run_id && (o.status === 'open' || o.status === 'sent') && o.contract === line.contract)
    const first = mine[0]
    if (first?.live) {
      notes.push({ kind: 'waiting', after: line.instrument_id, text: liveWaitingWords(mine, line) })
    } else if (first) {
      const side = first.side
      const lots = mine.map((o) => o.lots)
      const sent = mine.map((o) => o.sent_at).sort()[0]
      const check = mine.map((o) => o.check_at).filter((c): c is string => c !== null).sort()[0]
      const orderWord = mine.length === 1 ? `1 ${side} order (${lots[0]} lots)` : `${mine.length} ${side} orders (${lots.slice(0, -1).join(', ')} and ${lots.at(-1)} lots)`
      notes.push({ kind: 'waiting', after: line.instrument_id, text: `${orderWord} sent ${fmtClockMs(sent)}; ${mine.length === 1 ? 'it fills' : 'they fill'} at the first ${side === 'buy' ? 'ask' : 'bid'}${check ? `; fill check at ${fmtTime(check)}` : ''}` })
    } else if (card.preparing) {
      notes.push({ kind: 'waiting', after: line.instrument_id, text: `Not sent yet: getting fresh prices and the margin check, until ${fmtTime(card.preparing.until)} at the latest` })
    }
  }
  if (card.state === 'needs_attention') {
    if (card.positions.some((p) => p.missing)) notes.push({ kind: 'missing', after: 'group', text: 'In red: what the run’s record says it holds and the paper ledger does not.' })
    if (card.positions.some((p) => p.kind === 'other')) notes.push({ kind: 'other', after: 'group', text: 'Not in the record: what the paper ledger holds for the run and its record does not.' })
  }
  const hedge = held.find((p) => p.kind === 'hedge')
  if (hedge) {
    const sale = card.schedule.find((a) => a.run_id === card.run_id && a.kind === 'hedge_sale')
    const saleAt = sale && istDay(sale.at) === today ? fmtHm(sale.at) : null
    const ended = hedgeOfEndedTrade(card, hedge)
    if (card.state === 'needs_attention') {
      notes.push({ kind: 'hedge', after: 'hedge', text: `Last night’s hedge: its ${card.settings.hedge_sell_at} sale waits, as every timer of this run does, until you check its positions.` })
    } else if (ended !== null) {
      const protectedSide = hedge.option === 'PE' ? 'Long' : 'Short'
      notes.push({ kind: 'hedge', after: 'hedge', text: `Last night’s hedge, bought for the ${protectedSide} (trade ${ended}, which has ended): sold at ${saleAt ?? card.settings.hedge_sell_at}, and its P&L counts in trade ${ended}` })
    } else if (saleAt) {
      notes.push({ kind: 'hedge', after: 'hedge', text: `Last night’s hedge: sold at ${saleAt}.` })
    }
  }
  if (expiring) notes.push({ kind: 'roll', after: 'group', text: rollNote(card, expiring, today) })
  return notes
}

/** Rule B6: "15 Dec expires today: both legs roll to 22 Dec at 13:30, strike chosen again, 77 lots". */
function rollNote(card: RunCard, leg: PositionLine, today: string): string {
  const head = `${dayMonth(leg.expiry)} expires today`
  const roll = card.schedule.find((a) => a.run_id === card.run_id && a.kind === 'roll' && istDay(a.at) === today)
  if (!roll) return `${head}: the legs settle at 15:30 at their intrinsic value if nothing closes them`
  const at = fmtHm(roll.at)
  const to = /^Roll to (\d{1,2} [A-Z][a-z]{2})\b/.exec(roll.what)?.[1]
  if (roll.what.startsWith('Square off')) return `${head}: rolls are stopped, so both legs are squared off at ${at}`
  if (roll.waits) return `${head}: the roll${to ? ` to ${to}` : ''} waits for the run’s next message (no strike had fresh prices at the roll time)`
  return `${head}: both legs roll to ${to ?? 'the next expiry'} at ${at}, strike chosen again, ${fmtInt(card.lots)} ${card.lots === 1 ? 'lot' : 'lots'}`
}

/** Positions' "Last match" (rule B5): the time, and what it found. */
export function lastMatchWords(match: LastMatch | null, runs: RunCard[]): { tone: LightTone; word: string; sub: string } {
  if (match === null) return { tone: 'off', word: 'Not yet', sub: 'each minute in market hours, and at start-up' }
  const word = match.kind === 'start_up' ? `Start-up ${fmtTime(match.at)}` : fmtTime(match.at)
  const label = (id: string) => runs.find((r) => r.run_id === id)?.label ?? 'a run'
  if (match.not_matched.length > 0) return { tone: 'bad', word, sub: `${match.not_matched.map(label).join(', ')} not matched` }
  const skipped = runs.filter((r) => r.status !== 'stopped' && !match.matched.includes(r.run_id))
  if (skipped.length === 0) return { tone: 'ok', word, sub: match.matched.length === 1 ? 'the run matched its record' : 'every run matched its record' }
  const why = (r: RunCard) => (r.state === 'needs_attention' ? 'needs attention' : r.operation !== null || r.preparing ? 'had orders out' : 'started since')
  const matched = match.matched.length === 1 ? '1 run matched' : `${fmtInt(match.matched.length)} runs matched`
  return { tone: 'ok', word, sub: `${matched}; ${skipped.map((r) => `${r.label} ${why(r)}`).join(', ')}` }
}

/**
 * Positions' "Open lines" (rule B1; 9b B2): "2 runs holding, 1 holding nothing", "1 run holding nothing", "3 runs holding:
 * 1 live, 2 paper" when both modes hold, "1 live run holding" when one mode is shown.
 */
export function openLinesSub(holding: number, waiting: number, nothing: number, modes: { live: number; paper: number; only: TradingMode | null } | null = null): string {
  const kind = modes?.only ? `${modes.only} ` : ''
  const runs = (n: number) => `${fmtInt(n)} ${kind}${n === 1 ? 'run' : 'runs'}`
  const split = modes !== null && modes.live > 0 && modes.paper > 0 ? `: ${fmtInt(modes.live)} live, ${fmtInt(modes.paper)} paper` : ''
  const parts: string[] = []
  if (holding) parts.push(`${runs(holding)} holding${split}`)
  if (waiting) parts.push(`${parts.length ? fmtInt(waiting) : runs(waiting)} waiting for a fill`)
  if (nothing) parts.push(`${parts.length ? fmtInt(nothing) : runs(nothing)} holding nothing`)
  return parts.length ? parts.join(split ? '; ' : ', ') : `no ${kind}run on this account`
}

/**
 * 9b B3: a live leg not filled yet, in the broker's words: "Sell open at the broker · limit 168.35 (best bid 170.10 less
 * 1%) · broker order 2190766871 · try 1 of 3 · check at 09:59:12. Not held until both legs fill." A part-filled order
 * says how many lots are filled.
 */
export function liveWaitingWords(orders: RunOrderRow[], line: Pick<PositionLine, 'kind'>): string {
  const each = orders.map((order) => {
    const live = order.live
    const where = `${orderSideWord(order.side)} ${order.status === 'sent' ? 'sent to the broker' : 'open at the broker'}`
    if (!live) return where
    const best = live.best_price !== null ? ` (${priceSource(order.side)} ${fmtPrice(live.best_price)}${live.room_percent !== null ? ` ${order.side === 'buy' ? 'plus' : 'less'} ${live.room_percent}%` : ''})` : ''
    const price = live.order_type === 'market' || live.limit_price === null ? 'market' : `limit ${fmtPrice(live.limit_price)}${best}`
    const filled = live.filled_lots > 0 ? `${fmtInt(live.filled_lots)} of ${fmtInt(order.lots)} lots filled` : null
    const parts = [where, price, live.broker_order_id ? `broker order ${live.broker_order_id}` : null, `try ${fmtInt(order.attempt)} of ${fmtInt(live.tries_at_most)}`, filled, order.check_at ? `check at ${fmtTime(order.check_at)}` : null]
    return parts.filter((part): part is string => part !== null).join(' · ')
  })
  return `${each.join('; ')}. Not held until ${line.kind === 'hedge' ? 'it fills' : 'both legs fill'}.`
}

/** The contract of an account's last broker match a line is in (9b B1). */
export const contractMatchOf = (match: BrokerMatchView | undefined, line: Pick<PositionLine, 'instrument_id'>) => match?.contracts.find((c) => c.instrument_id === line.instrument_id && c.runs.length > 0)

/**
 * Positions' "At the broker" cell for a live line (9b B1, B4): the units the broker held at the last minute match
 * ("+65", "+130" for 2 runs), "sits out" while its orders are out, the next match for a line newer than the last one,
 * and both figures where they differ ("0", the run −65).
 */
export type BrokerCell = { kind: 'units' | 'muted' | 'differs'; main: string; sub: string | null; title: string | null }

export function brokerCell(line: PositionLine, match: BrokerMatchView | undefined, nextMatch: string): BrokerCell {
  const muted = (main: string, title: string | null = null): BrokerCell => ({ kind: 'muted', main, sub: null, title })
  if (line.waiting) return muted('sits out', 'Its order is out at the broker: the minute match leaves this contract out until it fills')
  if (!match) return muted('not matched yet', 'The first match runs once the client account is logged in')
  const c = contractMatchOf(match, line)
  if (!c) return muted(`next match ${nextMatch}`, `The last match, at ${fmtTime(match.at)}, came before this line`)
  if (c.state === 'sat_out') return muted('sits out', `A live run had orders out in it at the ${fmtTime(match.at)} match`)
  const runs = c.runs.length > 1 ? `the ${fmtInt(c.runs.length)} runs` : 'the run'
  if (c.state === 'differs') return { kind: 'differs', main: signedUnits(c.broker_units), sub: `${runs} ${signedUnits(c.runs_units)}`, title: `Read twice at the broker; the second read at ${fmtTime(match.at)}` }
  return { kind: 'units', main: signedUnits(c.broker_units), sub: c.runs.length > 1 ? `for ${fmtInt(c.runs.length)} runs` : null, title: `At the broker at the ${fmtTime(match.at)} match: + bought, − sold` }
}

/** A match may come this long after its whole minute before the broker's figures count as old (9b edge cases). */
const MATCH_LATE_MS = 30_000

/**
 * Why the broker's figures on Positions are old, or `null` (9b edge cases): the last read failed, so they are from the
 * match before it; or the next minute's match did not come (the session ended, the market closed), so they are from
 * the last one. They are then shown dimmed with these words.
 */
export function brokerFiguresOld(match: BrokerMatchView | undefined, now: string): string | null {
  if (!match) return null
  if (match.outcome === 'not_read') return `From an earlier match: the ${fmtTime(match.at)} read failed`
  const at = toMs(match.at)
  const due = at - (at % 60_000) + 60_000
  return toMs(now) > due + MATCH_LATE_MS ? `From the ${fmtTime(match.at)} match: the next match did not come` : null
}

/** 9b B4: the note under a line that differs from the broker: "The broker holds none: read twice, the second time at 11:25:02." */
export function differsNote(c: Pick<ContractMatch, 'broker_units'>, match: Pick<BrokerMatchView, 'at'>): string {
  return `The broker holds ${c.broker_units === 0 ? 'none' : signedUnits(c.broker_units)}: read twice, the second time at ${fmtTime(match.at)}.`
}

/** "1 lot", "3 lots", "130 units" when the units are not whole lots or the lot size is not known. */
function quantityWords(units: number, lotSize: number | null): string {
  if (lotSize && lotSize > 0 && units % lotSize === 0) return `${fmtInt(units / lotSize)} ${units === lotSize ? 'lot' : 'lots'}`
  return `${fmtInt(units)} units`
}

const LEG_NAME: Record<PositionLine['kind'], string> = { call_leg: 'the call', put_leg: 'the put', hedge: 'the hedge', other: 'the other line' }

/**
 * 9b B4: the banner over a live run whose record and the broker differ: the run, the contract, the time and what to do.
 * "At 11:25:02 CLIENT-04 held no NIFTY 22 Dec 24300 PE at the broker, where this run holds 1 lot sold. Nothing new opens
 * on this run and its timers wait; the call is kept as it is. Check positions shows both sides and what you can do."
 */
export function differsBanner(card: RunCard, match: BrokerMatchView | undefined): { title: string; body: string } {
  const title = `${card.label} differs from the broker`
  const differing = match?.contracts.filter((c) => c.state === 'differs' && c.runs.includes(card.run_number)) ?? []
  const lotSize = (c: ContractMatch) => c.lot_size ?? card.lot_size
  const facts = differing.map((c) => {
    const held = c.broker_units === 0 ? `no ${c.contract}` : `${quantityWords(Math.abs(c.broker_units), lotSize(c))} ${c.broker_units > 0 ? 'bought' : 'sold'} of ${c.contract}`
    const own = card.positions.find((p) => p.instrument_id === c.instrument_id && !p.waiting)
    const where =
      c.runs.length > 1 || !own
        ? `where the live runs hold ${c.runs_units === 0 ? 'none' : `${quantityWords(Math.abs(c.runs_units), lotSize(c))} ${c.runs_units > 0 ? 'bought' : 'sold'}`}`
        : `where this run holds ${quantityWords(own.units, lotSize(c))} ${own.side}`
    return `${held} at the broker, ${where}`
  })
  const head = match && facts.length > 0 ? `At ${fmtTime(match.at)} ${card.account_name} held ${facts.join('; and ')}.` : `${card.attention?.words ?? 'The broker’s positions differ from what the live runs hold'}.`
  const kept = card.positions.filter((p) => !p.waiting && !p.missing && !differing.some((c) => c.instrument_id === p.instrument_id)).map((p) => LEG_NAME[p.kind])
  const keptWords = kept.length === 0 ? '' : `; ${kept.length === 1 ? `${kept[0]} is kept as it is` : `${kept.slice(0, -1).join(', ')} and ${kept.at(-1)} are kept as they are`}`
  return { title, body: `${head} Nothing new opens on this run and its timers wait${keptWords}. Check positions shows both sides and what you can do.` }
}

/**
 * Positions' "Last match" for the live runs (9b B2): with the broker, every minute in market hours. "Broker 11:24:00",
 * "Broker 11:25:02: differs", "Broker 11:25:02: not read", or not yet; amber when the next minute's match did not come in
 * market hours (`missed`, 9b edge cases).
 */
export function brokerMatchLamp(match: BrokerMatchView | undefined, liveRuns: RunCard[], nextMatch: string, missed = false): { tone: LightTone; word: string; sub: string } {
  if (liveRuns.length === 0) return { tone: 'off', word: 'No match', sub: 'the broker is matched while a live run exists' }
  if (!match) return { tone: 'off', word: 'Broker: not yet', sub: 'matched once the client account is logged in' }
  const at = `${match.kind === 'start_up' ? 'start-up ' : ''}${fmtTime(match.at)}`
  if (match.outcome === 'not_read') return { tone: 'warn', word: `Broker ${at}: not read`, sub: match.detail ?? 'the broker’s positions could not be read; read again next minute' }
  if (match.outcome === 'differs') {
    const parts = match.contracts
      .filter((c) => c.state === 'differs')
      .flatMap((c) => {
        const holders = liveRuns.filter((r) => c.runs.includes(r.run_number))
        return holders.length === 0 ? [c.contract] : holders.map((r) => `${r.label}’s ${LEG_NAME[r.positions.find((p) => p.instrument_id === c.instrument_id)?.kind ?? 'other'].replace(/^the /, '')}`)
      })
    return { tone: 'bad', word: `Broker ${at}: differs`, sub: parts.join(', ') }
  }
  if (missed) return { tone: 'warn', word: `Broker ${at}`, sub: 'the next match did not come; the figures at the broker are from then' }
  // "the next at 11:25:00", "the next when the market opens"
  const next = /^\d/.test(nextMatch) ? `at ${nextMatch}` : nextMatch
  return { tone: 'ok', word: `Broker ${at}`, sub: `every minute in market hours; matches; the next ${next}` }
}

/** Positions' "Prices" tile (rules B2, B6): Live with the last tick, Closed (LTP is the close), or Down since when. */
export function pricesWords(md: MarketDataStatus | null, newest: string | null): { tone: LightTone; word: string; sub: string; downSince: string | null } {
  const tile = (tone: LightTone, word: string, sub: string, downSince: string | null = null) => ({ tone, word, sub, downSince })
  if (!md) return tile('off', 'Starting', 'Market Data is starting')
  const c = md.connection
  switch (c.state) {
    case 'not_set_up':
      return tile('off', 'Not set up', 'set Market Data up first')
    case 'waiting':
      return tile('off', 'Not connected', `logs in at ${fmtHm(c.next_login_at)}`)
    case 'logging_in':
      return tile('warn', 'Connecting', `since ${fmtTime(c.since)}`)
    case 'retrying':
    case 'key_in_use_elsewhere':
      return tile('bad', 'Down', `since ${fmtTime(c.since)}, reconnecting`, c.since)
    case 'disconnected':
      return tile('bad', 'Down', `since ${fmtTime(c.at)}`, c.at)
    case 'login_refused':
      return tile('bad', 'Down', `login refused at ${fmtTime(c.at)}`, c.at)
    case 'no_key_store':
      return tile('bad', 'Down', 'no key store: see Market Data')
    case 'connected':
      break
  }
  if (md.stream.state === 'reconnecting') return tile('bad', 'Down', `since ${fmtTime(md.stream.since)}, reconnecting`, md.stream.since)
  if (md.stream.state !== 'connected') return tile('warn', 'Connecting', 'the price stream is starting')
  switch (md.prices.state) {
    case 'market_closed':
      return tile('off', 'Closed', 'LTP is the last close')
    case 'fresh':
      return tile('ok', 'Live', newest ? `last tick ${fmtTime(newest)}` : 'prices fresh')
    case 'spot_ended':
      return tile('ok', 'Live', 'option prices, until 15:45')
    case 'opening':
      return tile('ok', 'Opening', 'the first prices of the day')
    case 'stale':
      return tile('warn', 'Stale', md.prices.since ? `${md.prices.name} since ${fmtTime(md.prices.since)}` : `${md.prices.name}: no new trade`)
    case 'not_moving':
      return tile('warn', 'Not moving', 'no price has changed for a while')
    case 'clock_behind':
      return tile('warn', 'Check the PC clock', 'the clock is behind the exchange')
    case 'not_streaming':
      return tile('bad', 'Down', 'no price stream')
  }
}
