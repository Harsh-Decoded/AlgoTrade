import { describe, expect, it } from 'vitest'
import {
  brokerCell,
  brokerFiguresOld,
  brokerMatchLamp,
  childWords,
  decisionFacts,
  differsBanner,
  differsNote,
  elapsedWords,
  fillSideWords,
  filledPriceSub,
  groupState,
  groupSub,
  isFailedOrder,
  isSlow,
  lastMatchWords,
  latencySub,
  latencyWords,
  legName,
  liveWaitingWords,
  noHedgeLine,
  notSentWords,
  openLinesSub,
  orderSideWord,
  orderStatus,
  orderTypeWords,
  ordersAfterCount,
  positionNotes,
  priceSource,
  pricesWords,
  quoteWords,
  tryWords,
} from './recordWords'
import type { BrokerMatchView, ContractMatch } from '@/lib/engine/types'
import { LIVE_ID, decisionView, liveOrder, livePutOrder, notSent, paperOrder } from '@/test/records'
import { connected, marketData } from '@/test/rows'
import { TODAY, leg, liveCard, runCard } from '@/test/runs'

describe('how long (rules C3, C10, D1)', () => {
  it('writes durations as the previews do', () => {
    expect(elapsedWords(0.4)).toBe('<1 ms')
    expect(elapsedWords(230)).toBe('230 ms')
    expect(elapsedWords(999.4)).toBe('999 ms')
    expect(elapsedWords(4250)).toBe('4.25 s')
    expect(elapsedWords(10_340)).toBe('10.34 s')
    expect(latencyWords(1_204_000)).toBe('1.20 s')
    expect(elapsedWords(1105)).toBe('1.11 s')
    expect(elapsedWords(22_500)).toBe('22.50 s')
  })

  it('is slow only above the 500 ms target (plan p.19)', () => {
    expect(isSlow(500_000)).toBe(false)
    expect(isSlow(500_001)).toBe(true)
  })
})

describe('an order (rules C1, C2, C8)', () => {
  it('names its child order, side and the price it fills at (Q-16)', () => {
    expect(childWords(paperOrder())).toBe('1 of 2')
    expect(orderSideWord('buy')).toBe('Buy')
    expect(priceSource('buy')).toBe('best ask')
    expect(priceSource('sell')).toBe('best bid')
  })

  it('says each status with its time, and how long a fill waited for its price when it did', () => {
    expect(orderStatus(paperOrder())).toEqual({ tone: 'success', word: 'Filled', sub: '09:15:04.119' })
    expect(orderStatus(paperOrder({ side: 'sell', waited_ms: 950, filled_at: '2026-12-15T03:45:05.213Z' }))).toEqual({ tone: 'success', word: 'Filled', sub: '09:15:05.213 · waited 0.95 s for a bid' })
    expect(orderStatus(paperOrder({ status: 'open', check_at: '2026-12-15T03:45:14.118Z' }))).toEqual({ tone: 'warning', word: 'Open', sub: 'waiting for an ask · fill check 09:15:14' })
    expect(orderStatus(paperOrder({ status: 'not_filled', side: 'sell' }))).toEqual({ tone: 'destructive', word: 'Not filled', sub: 'no bid · cancelled at its 10 s check' })
    expect(orderStatus(paperOrder({ status: 'cancelled', cancelled_at: '2026-12-15T04:00:00Z' }))).toEqual({ tone: 'neutral', word: 'Cancelled', sub: 'the app stopped · cancelled 09:30:00' })
  })
})

describe('a live order (9b C1, C2, C4)', () => {
  it('names its try out of the run’s tries; a paper order only its second try', () => {
    expect(tryWords(liveOrder())).toEqual({ text: 'try 1 of 3', strong: false })
    expect(tryWords(liveOrder({ attempt: 2 }))).toEqual({ text: 'try 2 of 3', strong: false })
    expect(tryWords(paperOrder())).toBeNull()
    expect(tryWords(paperOrder({ attempt: 2 }))).toEqual({ text: '2nd try', strong: true })
  })

  it('the order: a limit with where its price came from, a market order after its tries, a paper order at the best ask or bid', () => {
    expect(orderTypeWords(liveOrder())).toEqual({ main: 'Limit', price: '184.30', sub: 'best ask 182.45 + 1%' })
    expect(orderTypeWords(livePutOrder())).toEqual({ main: 'Limit', price: '168.35', sub: 'best bid 170.10 − 1%' })
    // a cheap contract: the tick rounds the limit further from the best price than the run's room
    expect(orderTypeWords(livePutOrder({}, { limit_price: '7.30', best_price: '7.40', room_percent: '1.4' })).sub).toBe('best bid 7.40 − 1.4%')
    const market = { order_type: 'market' as const, limit_price: null, best_price: null, room_percent: null }
    expect(orderTypeWords(liveOrder({ attempt: 3 }, { ...market, limit_tries_before: 2 }))).toEqual({ main: 'Market', price: null, sub: 'after 2 limit tries' })
    expect(orderTypeWords(liveOrder({ attempt: 2 }, { ...market, limit_tries_before: 1 })).sub).toBe('after 1 limit try')
    expect(orderTypeWords(liveOrder({ attempt: 2 }, market)).sub).toBe('after 1 market try')
    expect(orderTypeWords(liveOrder({}, market)).sub).toBe('')
    expect(orderTypeWords(paperOrder())).toEqual({ main: 'At the best ask', price: null, sub: 'paper ledger' })
  })

  it('each state in the broker’s terms, with the broker’s order number and words (9 C5 to C8)', () => {
    const none = { filled_lots: 0, executions: 0 }
    expect(orderStatus(liveOrder())).toEqual({ tone: 'success', word: 'Filled', sub: 'broker 2190766863' })
    expect(orderStatus(liveOrder({ status: 'sent' }, { ...none, state: null, broker_order_id: null }))).toEqual({ tone: 'warning', word: 'Sent', sub: 'waiting for the broker’s answer' })
    expect(orderStatus(liveOrder({ status: 'open', check_at: '2026-12-17T04:29:11.648Z' }, { ...none, state: 'open' }))).toEqual({ tone: 'warning', word: 'Open', sub: 'at the broker · broker 2190766863 · check at 09:59:11' })
    expect(orderStatus(liveOrder({ status: 'open', lots: 5 }, { state: 'cancel_sent', filled_lots: 2, executions: 1 })).sub).toBe('2 of 5 lots filled · broker 2190766863 · cancelling at its check')
    expect(orderStatus(liveOrder({ status: 'open' }, { ...none, state: 'outcome_unknown', broker_order_id: null }))).toEqual({ tone: 'warning', word: 'No answer', sub: 'looking it up at the broker by its tag' })
    expect(orderStatus(liveOrder({ status: 'part_filled', lots: 5, cancelled_at: '2026-12-18T04:42:12.030Z' }, { state: 'cancelled', filled_lots: 3, executions: 2 })).sub).toBe('3 of 5 lots · broker 2190766863 · the rest cancelled at its check, 10:12:12.030')
    expect(orderStatus(liveOrder({ status: 'not_filled', cancelled_at: '2026-12-17T04:29:13.141Z' }, { ...none, state: 'cancelled' }))).toEqual({ tone: 'destructive', word: 'Not filled', sub: 'broker 2190766863 · cancelled at its check, 09:59:13.141' })
    expect(orderStatus(liveOrder({ status: 'cancelled', lots: 5 }, { state: 'cancelled', filled_lots: 2, executions: 1, detail: 'IOC: the rest cancelled' })).sub).toBe('2 of 5 lots filled · broker 2190766863: “IOC: the rest cancelled”')
    expect(orderStatus(liveOrder({ status: 'cancelled' }, { ...none, state: 'cancelled' })).sub).toBe('broker 2190766863 · by the exchange or the broker')
    expect(orderStatus(liveOrder({ status: 'rejected' }, { ...none, state: 'rejected', detail: 'Rejected: risk check' }))).toEqual({ tone: 'destructive', word: 'Rejected', sub: 'broker 2190766863: “Rejected: risk check” · never sent again' })
    expect(orderStatus(liveOrder({ status: 'rejected' }, { ...none, state: 'rejected', broker_order_id: null, detail: 'Rejected: risk check' })).sub).toBe('“Rejected: risk check” · never sent again')
    expect(orderStatus(liveOrder({ status: 'not_found' }, { ...none, state: 'not_found', broker_order_id: null }))).toEqual({ tone: 'destructive', word: 'Not found', sub: 'no answer, and not at the broker by its tag · the run needs attention' })
    expect(orderStatus(liveOrder({ status: 'not_sent' }, { ...none, state: 'not_sent', broker_order_id: null, detail: 'the session ended before it went' })).sub).toBe('the session ended before it went')
  })

  it('red when nothing filled and nothing will', () => {
    expect(isFailedOrder(liveOrder({ status: 'rejected' }))).toBe(true)
    expect(isFailedOrder(liveOrder({ status: 'not_found' }))).toBe(true)
    expect(isFailedOrder(liveOrder({ status: 'part_filled' }))).toBe(false)
    expect(isFailedOrder(paperOrder({ status: 'not_filled' }))).toBe(true)
  })

  it('under the price: the fill time or the executions; under the latency: why, and the broker’s answer time', () => {
    expect(filledPriceSub(liveOrder())).toBe('at 09:59:02.655')
    expect(filledPriceSub(liveOrder({}, { executions: 2 }))).toBe('2 executions')
    expect(filledPriceSub(paperOrder())).toBeNull()
    expect(latencySub(liveOrder())).toBe('broker 85 ms')
    expect(latencySub(livePutOrder())).toBe('after the call filled · broker 71 ms')
    expect(latencySub(liveOrder({}, { answered_us: null }))).toBeNull()
    expect(latencySub(paperOrder())).toBe('fresh prices at the open')
  })

  it('the summary’s count says how many are live (9b C3)', () => {
    expect(ordersAfterCount({ orders: 7, live: 2 })).toBe('orders: 2 live, 5 paper')
    expect(ordersAfterCount({ orders: 4, live: 4 })).toBe('orders, all live')
    expect(ordersAfterCount({ orders: 2, live: 0 })).toBe('orders, all paper')
    expect(ordersAfterCount({ orders: 1, live: 1 })).toBe('order, live')
    expect(ordersAfterCount({ orders: 0, live: 0 })).toBe('orders')
  })
})

describe('a fill (rules D1, D2)', () => {
  it('says its side, a settlement which way', () => {
    expect(fillSideWords('bought')).toEqual({ word: 'Bought', tone: 'buy' })
    expect(fillSideWords('settled_bought')).toEqual({ word: 'Settled (bought back)', tone: 'settled' })
    expect(fillSideWords('settled_sold')).toEqual({ word: 'Settled (sold)', tone: 'settled' })
  })

  it('names the quote it used, or the intrinsic value and spot at expiry', () => {
    expect(quoteWords({ quote: 'ask', quote_at: '2026-12-15T03:45:04.002Z', spot: null })).toEqual({ main: 'best ask', sub: '09:15:04.002' })
    expect(quoteWords({ quote: 'bid', quote_at: null, spot: null })).toEqual({ main: 'best bid', sub: 'quote time not kept' })
    expect(quoteWords({ quote: 'expiry', quote_at: null, spot: '24288.95' })).toEqual({ main: 'intrinsic value', sub: 'from spot 24,288.95' })
  })

  it('a live execution names the broker’s trade number; a position taken by Check positions says so (9b D1, D2)', () => {
    expect(quoteWords({ quote: 'execution', quote_at: null, spot: null, trade_number: '3308927' })).toEqual({ main: 'Trade 3308927', sub: 'the broker’s execution' })
    expect(quoteWords({ quote: 'taken', quote_at: null, spot: null, trade_number: null })).toEqual({ main: 'Taken from the broker', sub: 'by Check positions' })
  })
})

describe('a decision picked (rule A6)', () => {
  it('a timed hedge sale: no strike, no margin, one order', () => {
    const facts = decisionFacts(decisionView({ decision_id: 5099, decided_at: '2026-12-15T03:46:00Z', trigger: 'timer', what: 'Hedge sale at 09:16', prepared_ms: null, strike: null, expiry: null, call_price: null, put_price: null, difference: null, margin_required: null, margin_available: null, margin_freed: null, orders: 1, filled: 1 }))
    expect(facts).toEqual(['Showing D-5099 only: NIFTY EMA Band #1, hedge sale at 09:16 by its timer at 09:16:00', '1 order, filled'])
  })

  it('sent without a margin figure: margin not known (y2)', () => {
    const facts = decisionFacts(decisionView({ margin_required: null, margin_available: '342118.50', margin_freed: null, margin_not_known: true }))
    expect(facts.slice(-2)).toEqual(['margin not known', '8 orders, all filled'])
  })

  it('some orders not filled yet', () => {
    expect(decisionFacts(decisionView({ orders: 8, filled: 6 })).at(-1)).toBe('8 orders, 6 filled')
  })
})

describe('an opening that sent nothing (rule C4)', () => {
  it('margin short, margin not checked, no fresh prices', () => {
    expect(notSentWords(notSent())).toEqual({ tone: 'destructive', word: 'Margin short', why: '₹71,40,600.00 needed, ₹62,95,166.75 available', missing: '₹8,45,433.25 missing', after: 'the run paused' })
    expect(notSentWords(notSent({ outcome: 'margin_not_checked', detail: null })).why).toBe('the broker gave no margin figure')
    expect(notSentWords(notSent({ outcome: 'not_placed', detail: null }))).toEqual({ tone: 'warning', word: 'Nothing sent', why: 'no strike had fresh prices within 10 s', missing: null, after: 'the next message tries again' })
    // brief ALG-24 N9: no message comes after the day's last one
    expect(notSentWords(notSent({ outcome: 'not_placed', at: '2026-12-15T10:01:11Z' })).after).toBe('it tries again at 09:15')
  })

  it('a live run’s margin is the broker’s (9b C5)', () => {
    expect(notSentWords(notSent({ mode: 'live' })).why).toBe('₹71,40,600.00 needed, ₹62,95,166.75 available at the broker')
  })
})

describe('Positions (rules B1-B6)', () => {
  it('a run held since an earlier day, and its line under the name', () => {
    const card = runCard({ money: { ...runCard().money, trade_entered_at: '2026-12-11T05:01:02Z', trade_number: 4 } })
    expect(groupState(card, TODAY)).toEqual({ tone: 'ok', word: 'Long since Fri 11 Dec 10:31' })
    expect(groupSub(card)).toBe('ADC TF · 77 lots · trade 4')
    expect(groupSub(runCard({ positions: [] }))).toBe('ADC TF · 77 lots · holds nothing')
  })

  it('names a leg, last night’s hedge of an ended trade, and a line the record does not know', () => {
    const card = runCard()
    expect(legName(card, leg())).toBe('Call leg')
    expect(legName(card, leg({ kind: 'hedge', trade: 3 }))).toBe('Hedge · trade 3')
    expect(legName(card, leg({ kind: 'other' }))).toBe('Not in the record')
  })

  it('a run without its hedge says when it is bought', () => {
    const card = runCard({ schedule: [{ at: '2026-12-15T09:45:00Z', run_id: runCard().run_id, label: 'NIFTY ADC TF #1', kind: 'hedge_buy', what: 'Buy hedge: PE about 3% below spot, 22 Dec, 77 lots', waits: false }] })
    expect(noHedgeLine(card)).toBe('None now · bought at 15:15 (PE about 3% below spot, 22 Dec)')
  })

  it('a leg waiting for its fill names its orders and the fill check (rule B3)', () => {
    const line = leg({ waiting: true, contract: 'NIFTY 22 Dec 24300 CE', instrument_id: 42001 })
    const card = runCard({ positions: [line] })
    const orders = [
      paperOrder({ run_id: card.run_id, contract: 'NIFTY 22 Dec 24300 CE', side: 'sell', status: 'open', lots: 27, sent_at: '2026-12-15T03:45:04.259Z', check_at: '2026-12-15T03:45:14.259Z' }),
      paperOrder({ run_id: card.run_id, contract: 'NIFTY 22 Dec 24300 CE', side: 'sell', status: 'open', lots: 19, sent_at: '2026-12-15T03:45:04.260Z', check_at: '2026-12-15T03:45:14.260Z' }),
    ]
    expect(positionNotes(card, TODAY, orders)).toContainEqual({ kind: 'waiting', after: 42001, text: '2 sell orders (27 and 19 lots) sent 09:15:04.259; they fill at the first bid; fill check at 09:15:14' })
  })

  it('the last match: not yet, a run not matched, and runs left out with why (rule B5)', () => {
    const card = runCard()
    expect(lastMatchWords(null, [card])).toEqual({ tone: 'off', word: 'Not yet', sub: 'each minute in market hours, and at start-up' })
    expect(lastMatchWords({ at: '2026-12-15T05:54:00Z', kind: 'minute', matched: [card.run_id], not_matched: [] }, [card])).toEqual({ tone: 'ok', word: '11:24:00', sub: 'the run matched its record' })
    expect(lastMatchWords({ at: '2026-12-15T03:47:40Z', kind: 'start_up', matched: [], not_matched: [card.run_id] }, [card])).toEqual({ tone: 'bad', word: 'Start-up 09:17:40', sub: 'NIFTY ADC TF #1 not matched' })
    const busy = runCard({ run_id: 'busy', label: 'NIFTY EMA Band #1', operation: 'reverse' })
    expect(lastMatchWords({ at: '2026-12-15T05:54:00Z', kind: 'minute', matched: [card.run_id], not_matched: [] }, [card, busy]).sub).toBe('1 run matched; NIFTY EMA Band #1 had orders out')
  })

  it('counts the runs by what they hold', () => {
    expect(openLinesSub(2, 0, 1)).toBe('2 runs holding, 1 holding nothing')
    expect(openLinesSub(0, 0, 1)).toBe('1 run holding nothing')
    expect(openLinesSub(1, 1, 0)).toBe('1 run holding, 1 waiting for a fill')
    expect(openLinesSub(0, 0, 0)).toBe('no run on this account')
  })

  it('the prices tile: live with the last tick, closed, and down since when (rules B2, B6)', () => {
    expect(pricesWords(connected(), '2026-12-15T05:54:30Z')).toMatchObject({ tone: 'ok', word: 'Live', sub: 'last tick 11:24:30' })
    expect(pricesWords(connected({ prices: { state: 'spot_ended' } }), '2026-12-15T09:59:59Z')).toMatchObject({ tone: 'ok', word: 'Live', sub: 'option prices, until 15:45' })
    expect(pricesWords(marketData(), null)).toMatchObject({ tone: 'off', word: 'Not set up' })
    expect(pricesWords(null, null)).toMatchObject({ word: 'Starting' })
  })
})

describe('Positions with live runs (9b B1-B5)', () => {
  // NIFTY ADC TF #2 (run 3) holds 1 lot Long; CLIENT-04's 11:24:00 match found both legs as the run holds them
  const call: ContractMatch = { segment: 'NSEFO', instrument_id: 35021, contract: 'NIFTY 22 Dec 24300 CE', broker_units: 65, runs_units: 65, runs: [3], state: 'matches', lot_size: 65 }
  const put: ContractMatch = { ...call, instrument_id: 35022, contract: 'NIFTY 22 Dec 24300 PE', broker_units: -65, runs_units: -65 }
  const match = (over: Partial<BrokerMatchView> = {}): BrokerMatchView => ({
    account_id: '0193f5a2-0000-7000-8000-0000000000c4',
    account_name: 'CLIENT-04',
    at: '2026-12-15T05:54:00Z',
    kind: 'minute',
    outcome: 'matched',
    contracts: [call, put],
    detail: null,
    ...over,
  })
  /** 11:25:02: the put was bought back outside the app, so the broker holds none of it (9a E2, E3). */
  const putGone = match({ at: '2026-12-15T05:55:02Z', outcome: 'differs', contracts: [call, { ...put, broker_units: 0, state: 'differs' }] })
  const differing = liveCard({
    state: 'needs_attention',
    state_words: 'Needs attention',
    attention: { code: 'broker_differs', words: 'The broker’s positions differ from what the live runs hold' },
    light: { tone: 'error', words: 'Needs attention: The broker’s positions differ from what the live runs hold.', short: 'Needs attention' },
  })

  it('a live run’s line under its name says where its legs are; a broker difference reads in a few words (B1, B4)', () => {
    expect(groupSub(liveCard())).toBe('ADC TF · 1 lot · trade 1 · CLIENT-04 at the broker')
    expect(groupState(differing, TODAY)).toEqual({ tone: 'bad', word: 'Needs attention: differs from the broker' })
    expect(groupSub(differing)).toBe('ADC TF · 1 lot · trade 1 · CLIENT-04 at the broker')
    // a paper run that needs attention keeps the 8b words
    const paper = runCard({
      state: 'needs_attention',
      attention: { code: 'orders_out_at_restart', words: 'Orders were out when the app stopped' },
      light: { tone: 'error', words: 'Needs attention: orders were out when the app stopped', short: 'Needs attention' },
    })
    expect(groupState(paper, TODAY)).toEqual({ tone: 'bad', word: 'Needs attention: orders were out when the app stopped' })
    expect(groupSub(paper)).toBe('ADC TF · 77 lots')
  })

  it('the broker’s cell: its units at the last match, sits out while an order is out, the next match for a newer line, both figures where they differ (B1, B3, B4)', () => {
    const [callLine, putLine] = liveCard().positions
    expect(brokerCell(callLine!, match(), '11:25:00')).toEqual({ kind: 'units', main: '+65', sub: null, title: 'At the broker at the 11:24:00 match: + bought, − sold' })
    expect(brokerCell(putLine!, match(), '11:25:00')).toMatchObject({ kind: 'units', main: '−65', sub: null })
    expect(brokerCell({ ...putLine!, waiting: true }, match(), '11:25:00')).toMatchObject({ kind: 'muted', main: 'sits out' })
    expect(brokerCell(callLine!, undefined, 'once the account is logged in')).toMatchObject({ kind: 'muted', main: 'not matched yet' })
    expect(brokerCell(callLine!, match({ contracts: [] }), '11:25:00')).toMatchObject({ kind: 'muted', main: 'next match 11:25:00' })
    expect(brokerCell(callLine!, match({ contracts: [{ ...call, state: 'sat_out' }] }), '11:25:00')).toMatchObject({ kind: 'muted', main: 'sits out' })
    // a contract the broker holds for no live run is never a run's line
    expect(brokerCell(callLine!, match({ contracts: [{ ...call, runs: [], runs_units: 0, state: 'not_from_app' }] }), '11:25:00')).toMatchObject({ main: 'next match 11:25:00' })
    expect(brokerCell(callLine!, match({ contracts: [{ ...call, broker_units: 130, runs_units: 130, runs: [3, 4] }] }), '11:25:00')).toMatchObject({ kind: 'units', main: '+130', sub: 'for 2 runs' })
    expect(brokerCell(putLine!, putGone, '11:26:00')).toEqual({ kind: 'differs', main: '0', sub: 'the run −65', title: 'Read twice at the broker; the second read at 11:25:02' })
    expect(differsNote(putGone.contracts[1]!, putGone)).toBe('The broker holds none: read twice, the second time at 11:25:02.')
    expect(differsNote({ broker_units: -130 }, putGone)).toBe('The broker holds −130: read twice, the second time at 11:25:02.')
  })

  it('the banner over a run the broker differs from names the contract, the time and what is kept (B4)', () => {
    expect(differsBanner(differing, putGone)).toEqual({
      title: 'NIFTY ADC TF #2 differs from the broker',
      body: 'At 11:25:02 CLIENT-04 held no NIFTY 22 Dec 24300 PE at the broker, where this run holds 1 lot sold. Nothing new opens on this run and its timers wait; the call is kept as it is. Check positions shows both sides and what you can do.',
    })
    const doubled = match({ at: '2026-12-15T05:55:02Z', outcome: 'differs', contracts: [{ ...call, broker_units: 130, state: 'differs' }, { ...put, broker_units: -130, state: 'differs' }] })
    expect(differsBanner(differing, doubled).body).toBe(
      'At 11:25:02 CLIENT-04 held 2 lots bought of NIFTY 22 Dec 24300 CE at the broker, where this run holds 1 lot bought; and 2 lots sold of NIFTY 22 Dec 24300 PE at the broker, where this run holds 1 lot sold. Nothing new opens on this run and its timers wait. Check positions shows both sides and what you can do.',
    )
    // before the account's match is read: the run's own words
    expect(differsBanner(differing, undefined).body).toBe(
      'The broker’s positions differ from what the live runs hold. Nothing new opens on this run and its timers wait; the call and the put are kept as they are. Check positions shows both sides and what you can do.',
    )
  })

  it('the live runs’ last match: none without a live run, not yet, matched with the next, not read, and differs naming the leg (B2)', () => {
    const card = liveCard()
    expect(brokerMatchLamp(undefined, [], 'once the account is logged in')).toEqual({ tone: 'off', word: 'No match', sub: 'the broker is matched while a live run exists' })
    expect(brokerMatchLamp(undefined, [card], 'once the account is logged in')).toEqual({ tone: 'off', word: 'Broker: not yet', sub: 'matched once the client account is logged in' })
    expect(brokerMatchLamp(match(), [card], '11:25:00')).toEqual({ tone: 'ok', word: 'Broker 11:24:00', sub: 'every minute in market hours; matches; the next at 11:25:00' })
    expect(brokerMatchLamp(match({ kind: 'start_up', at: '2026-12-15T03:47:40Z' }), [card], '09:18:00').word).toBe('Broker start-up 09:17:40')
    expect(brokerMatchLamp(match({ at: '2026-12-15T05:55:00Z', outcome: 'not_read' }), [card], '11:26:00')).toEqual({
      tone: 'warn',
      word: 'Broker 11:25:00: not read',
      sub: 'the broker’s positions could not be read; read again next minute',
    })
    expect(brokerMatchLamp(putGone, [card], '11:26:00')).toEqual({ tone: 'bad', word: 'Broker 11:25:02: differs', sub: 'NIFTY ADC TF #2’s put' })
    // after the close the next match is the next market day's
    expect(brokerMatchLamp(match({ at: '2026-12-15T09:59:00Z' }), [card], 'when the market opens').sub).toBe('every minute in market hours; matches; the next when the market opens')
    expect(brokerMatchLamp(match(), [card], '11:25:00', true)).toEqual({ tone: 'warn', word: 'Broker 11:24:00', sub: 'the next match did not come; the figures at the broker are from then' })
    expect(brokerMatchLamp(putGone, [card], '11:26:00', true).tone).toBe('bad')
  })

  it('the broker’s figures are old once a minute’s match does not come, or the last read failed (9b edge cases)', () => {
    expect(brokerFiguresOld(undefined, '2026-12-15T05:54:31Z')).toBeNull()
    expect(brokerFiguresOld(match(), '2026-12-15T05:54:31Z')).toBeNull()
    // the 11:25 match may come until 11:25:30
    expect(brokerFiguresOld(match(), '2026-12-15T05:55:30Z')).toBeNull()
    expect(brokerFiguresOld(match(), '2026-12-15T05:55:31Z')).toBe('From the 11:24:00 match: the next match did not come')
    expect(brokerFiguresOld(putGone, '2026-12-15T05:56:29Z')).toBeNull()
    expect(brokerFiguresOld(match({ at: '2026-12-15T05:55:00Z', outcome: 'not_read' }), '2026-12-15T05:55:01Z')).toBe('From an earlier match: the 11:25:00 read failed')
  })

  it('a live leg not filled yet, in the broker’s words, with the lots filled so far (B3)', () => {
    const line = leg({ kind: 'put_leg', contract: 'NIFTY 22 Dec 24300 PE', instrument_id: 35022, option: 'PE', side: 'sold', lots: 1, units: 65, average_price: null, last_price: null, pnl: null, trade: null, waiting: true })
    const open = livePutOrder({ status: 'open', filled_at: null, price: null, check_at: '2026-12-17T04:29:12.701Z' }, { state: 'open', filled_lots: 0, executions: 0 })
    const words = 'Sell open at the broker · limit 168.35 (best bid 170.10 less 1%) · broker order 2190766871 · try 1 of 3 · check at 09:59:12. Not held until both legs fill.'
    expect(liveWaitingWords([open], line)).toBe(words)
    const part = livePutOrder({ status: 'open', lots: 5, units: 325, filled_at: null, price: null, check_at: '2026-12-17T04:29:12.701Z' }, { state: 'part_filled', filled_lots: 2, executions: 1 })
    expect(liveWaitingWords([part], line)).toBe('Sell open at the broker · limit 168.35 (best bid 170.10 less 1%) · broker order 2190766871 · try 1 of 3 · 2 of 5 lots filled · check at 09:59:12. Not held until both legs fill.')
    const sent = liveOrder({ status: 'sent', attempt: 3, filled_at: null, price: null }, { order_type: 'market', limit_price: null, broker_order_id: null, state: null, filled_lots: 0, executions: 0 })
    expect(liveWaitingWords([sent], leg({ kind: 'hedge', waiting: true }))).toBe('Buy sent to the broker · market · try 3 of 3. Not held until it fills.')
    // a live run's waiting line gets them as its note
    const card = liveCard({ run_id: LIVE_ID, positions: [line] })
    expect(positionNotes(card, TODAY, [open])).toContainEqual({ kind: 'waiting', after: 35022, text: words })
  })

  it('counts the runs by mode where both hold, and names the mode where one is shown (B2)', () => {
    expect(openLinesSub(3, 0, 1, { live: 1, paper: 2, only: null })).toBe('3 runs holding: 1 live, 2 paper; 1 holding nothing')
    expect(openLinesSub(2, 0, 0, { live: 0, paper: 2, only: null })).toBe('2 runs holding')
    expect(openLinesSub(1, 0, 0, { live: 1, paper: 0, only: 'live' })).toBe('1 live run holding')
    expect(openLinesSub(1, 1, 0, { live: 1, paper: 0, only: 'live' })).toBe('1 live run holding, 1 waiting for a fill')
    expect(openLinesSub(0, 0, 0, { live: 0, paper: 0, only: 'live' })).toBe('no live run on this account')
  })
})
