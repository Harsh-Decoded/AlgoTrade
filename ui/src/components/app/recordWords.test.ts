import { describe, expect, it } from 'vitest'
import { childWords, decisionFacts, elapsedWords, fillSideWords, groupState, groupSub, isSlow, lastMatchWords, latencyWords, legName, noHedgeLine, notSentWords, openLinesSub, orderSideWord, orderStatus, positionNotes, priceSource, pricesWords, quoteWords } from './recordWords'
import { decisionView, notSent, paperOrder } from '@/test/records'
import { connected, marketData } from '@/test/rows'
import { TODAY, leg, runCard } from '@/test/runs'

describe('how long (rules C3, C10, D1)', () => {
  it('writes durations as the previews do', () => {
    expect(elapsedWords(0.4)).toBe('<1 ms')
    expect(elapsedWords(230)).toBe('230 ms')
    expect(elapsedWords(999.4)).toBe('999 ms')
    expect(elapsedWords(4250)).toBe('4.25 s')
    expect(elapsedWords(10_340)).toBe('10.34 s')
    expect(latencyWords(1_204_000)).toBe('1.20 s')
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
})

describe('a decision picked (rule A6)', () => {
  it('a timed hedge sale: no strike, no margin, one order', () => {
    const facts = decisionFacts(decisionView({ decision_id: 5099, decided_at: '2026-12-15T03:46:00Z', trigger: 'timer', what: 'Hedge sale at 09:16', prepared_ms: null, strike: null, expiry: null, call_price: null, put_price: null, difference: null, margin_required: null, margin_available: null, margin_freed: null, orders: 1, filled: 1 }))
    expect(facts).toEqual(['Showing D-5099 only: NIFTY EMA Band #1, hedge sale at 09:16 by its timer at 09:16:00', '1 order, filled'])
  })

  it('some orders not filled yet', () => {
    expect(decisionFacts(decisionView({ orders: 8, filled: 6 })).at(-1)).toBe('8 orders, 6 filled')
  })
})

describe('an opening that sent nothing (rule C4)', () => {
  it('margin short, margin not checked, no fresh prices', () => {
    expect(notSentWords(notSent())).toEqual({ tone: 'destructive', word: 'Margin short', why: '₹71,40,600.00 needed, ₹62,95,166.75 available', missing: '₹8,45,433.25 missing', after: 'the run paused' })
    expect(notSentWords(notSent({ outcome: 'margin_not_checked', detail: null })).why).toBe('the broker’s margin calculator did not answer')
    expect(notSentWords(notSent({ outcome: 'not_placed', detail: null }))).toEqual({ tone: 'warning', word: 'Nothing sent', why: 'no strike had fresh prices within 10 s', missing: null, after: 'the next message tries again' })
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
    expect(pricesWords(marketData(), null)).toMatchObject({ tone: 'off', word: 'Not set up' })
    expect(pricesWords(null, null)).toMatchObject({ word: 'Starting' })
  })
})
