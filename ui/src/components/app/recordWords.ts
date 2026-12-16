// Words for the records screens (brief ALG-8b; approved previews docs/design/screens/positions and orders-and-trades):
// how long something took, an order's status, a fill's side and the quote it used, a decision's facts and a position's
// notes; Trade history's own words are in pages/trade-history/historyWords.ts. Times IST (addendum F.6); money and
// prices from the engine's decimal text, never through a float (standard 5.14).
import type { Tone } from './badges'
import type { LightTone } from './lights'
import { heldDirection, rupees } from './runWords'
import type { DecisionView, FillSide, LastMatch, MarketDataStatus, NotSent, PaperOrderRow, PositionLine, RunCard } from '@/lib/engine/types'
import { decisionRef } from '@/lib/engine/words'
import { fmtClockMs, fmtHm, fmtInt, fmtPrice, fmtShortDate, fmtStrike, fmtTime, istDay } from '@/lib/format'

/** The latency target from the message or timer to the order being sent (rule C3; plan p.19). */
export const LATENCY_TARGET_US = 500_000

/** A fill this long after sending counts as at once; a longer one says how long it waited for a price (rule C2). */
const WAITED_SHOWN_MS = 100

/** "<1 ms", "230 ms", "4.25 s", "10.34 s". */
export function elapsedWords(ms: number): string {
  if (ms < 1) return '<1 ms'
  if (ms < 999.5) return `${fmtInt(Math.round(ms))} ms`
  return `${(ms / 1000).toFixed(2)} s`
}

/** A latency stored in microseconds, as the previews write it. */
export const latencyWords = (us: number) => elapsedWords(us / 1000)

export const isSlow = (us: number) => us > LATENCY_TARGET_US

/** "1 of 2": the child order of the decision's step (rule C1). */
export const childWords = (row: Pick<PaperOrderRow, 'child' | 'children'>) => `${row.child} of ${row.children}`

/** A paper order's side as the plan writes it. */
export const orderSideWord = (side: PaperOrderRow['side']) => (side === 'buy' ? 'Buy' : 'Sell')

/** The price a paper order fills at (Q-16): a buy at the best ask, a sell at the best bid. */
export const priceSource = (side: PaperOrderRow['side']) => (side === 'buy' ? 'best ask' : 'best bid')

/** An order's status badge and its line under it (rule C2). */
export function orderStatus(row: PaperOrderRow): { tone: Tone; word: string; sub: string } {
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
    case 'cancelled':
      return { tone: 'neutral', word: 'Cancelled', sub: `the app stopped${row.cancelled_at ? ` · cancelled ${fmtTime(row.cancelled_at)}` : ''}` }
  }
}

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

/** The quote a fill used and its time; a settlement's intrinsic value and the spot it came from (rules D1, D2). */
export function quoteWords(row: { quote: 'ask' | 'bid' | 'expiry'; quote_at: string | null; spot: string | null }): { main: string; sub: string } {
  if (row.quote === 'expiry') return { main: 'intrinsic value', sub: row.spot ? `from spot ${fmtPrice(row.spot)}` : 'at expiry' }
  return { main: row.quote === 'ask' ? 'best ask' : 'best bid', sub: row.quote_at ? fmtClockMs(row.quote_at) : 'quote time not kept' }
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
  }
  facts.push(d.orders === 0 ? 'no order' : `${fmtInt(d.orders)} ${d.orders === 1 ? 'order' : 'orders'}, ${d.filled === d.orders ? (d.orders === 1 ? 'filled' : 'all filled') : `${fmtInt(d.filled)} filled`}`)
  return facts
}

/** An opening that sent no order (rule C4): its badge and why. */
export function notSentWords(row: NotSent): { tone: Tone; word: string; why: string; missing: string | null; after: string } {
  switch (row.outcome) {
    case 'margin_short': {
      const needed = row.margin_required ? `${rupees(row.margin_required)} needed` : 'margin needed'
      const available = row.margin_available ? `, ${rupees(row.margin_available)} available` : ''
      const freed = row.margin_freed && !/^[0.]+$/.test(row.margin_freed) ? ` + ${rupees(row.margin_freed)} freed` : ''
      return { tone: 'destructive', word: 'Margin short', why: `${needed}${available}${freed}`, missing: row.missing ? `${rupees(row.missing)} missing` : null, after: 'the run paused' }
    }
    case 'margin_not_checked':
      return { tone: 'destructive', word: 'Margin not checked', why: row.detail ?? 'the broker’s margin calculator did not answer', missing: null, after: 'the run paused' }
    default:
      return { tone: 'warning', word: 'Nothing sent', why: row.detail ?? 'no strike had fresh prices within 10 s', missing: null, after: 'the next message tries again' }
  }
}

// ---- Positions (rules B1 to B6)

/** The day and month of a contract's expiry, "15 Dec". */
const dayMonth = (day: string) => fmtShortDate(day).replace(/^\w+ /, '')

/** A run's state over its lines (rules B3, B5; addendum F.7): held since when, waiting in words, or why not. */
export function groupState(card: RunCard, today: string): { tone: LightTone; word: string } {
  if (card.state === 'needs_attention') return { tone: 'bad', word: card.light.words }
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

/** The line under a run's name: "ADC TF · 77 lots · trade 4", "… · D-5092" while its orders are out, "… · holds nothing". */
export function groupSub(card: RunCard): string {
  const lots = `${card.strategy_name} · ${fmtInt(card.lots)} ${card.lots === 1 ? 'lot' : 'lots'}`
  if (card.state === 'needs_attention') return lots
  if ((card.operation !== null || card.preparing) && card.decision_id !== null) return `${lots} · ${decisionRef(card.decision_id)}`
  if (card.positions.length === 0) return `${lots} · holds nothing`
  return card.money.trade_number !== null ? `${lots} · trade ${card.money.trade_number}` : lots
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

export function positionNotes(card: RunCard, today: string, orders: PaperOrderRow[]): PositionNote[] {
  const notes: PositionNote[] = []
  const held = card.positions.filter((p) => !p.waiting && !p.missing)
  const expiring = held.find((p) => (p.kind === 'call_leg' || p.kind === 'put_leg') && p.expiry === today)
  for (const line of card.positions.filter((p) => p.waiting)) {
    const mine = orders.filter((o) => o.run_id === card.run_id && o.status === 'open' && o.contract === line.contract)
    const first = mine[0]
    if (first) {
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

/** Positions' "Open lines" (rule B1): "2 runs holding, 1 holding nothing", "1 run holding nothing". */
export function openLinesSub(holding: number, waiting: number, nothing: number): string {
  const runs = (n: number) => `${fmtInt(n)} ${n === 1 ? 'run' : 'runs'}`
  const parts: string[] = []
  if (holding) parts.push(`${runs(holding)} holding`)
  if (waiting) parts.push(`${parts.length ? fmtInt(waiting) : runs(waiting)} waiting for a fill`)
  if (nothing) parts.push(`${parts.length ? fmtInt(nothing) : runs(nothing)} holding nothing`)
  return parts.length ? parts.join(', ') : 'no run on this account'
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
