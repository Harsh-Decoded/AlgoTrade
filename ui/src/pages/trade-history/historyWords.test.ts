import { describe, expect, it } from 'vitest'
import { dealsWords, failedOrderWords, lastedWords, legOrderWords, legShort, lotsPhrase, openedWords, resultNow, rollFrom, rollOutcomeWords, rollTo, rollsWords, sameAmount, stepLine, tradeMoment, tradeTotalWords, triggerWord } from './historyWords'
import type { FailedOrder } from '@/lib/engine/types'
import { RESULTS, legOrder, liveTrade, liveTradeDetail, rollRow, runResult, tradeDetail, tradeLeg } from '@/test/records'

describe('a finished trade (rule E4)', () => {
  it('lasted: hours and minutes within a day, otherwise trading days', () => {
    expect(lastedWords({ hours: 3, minutes: 39, trading_days: null })).toBe('3 h 39 min')
    expect(lastedWords({ hours: 0, minutes: 45, trading_days: null })).toBe('45 min')
    expect(lastedWords({ hours: 0, minutes: 0, trading_days: null })).toBe('under a minute')
    expect(lastedWords({ hours: null, minutes: null, trading_days: 1 })).toBe('1 trading day')
    expect(lastedWords({ hours: null, minutes: null, trading_days: 4 })).toBe('4 trading days')
  })

  it('rolls and moments', () => {
    expect(rollsWords(0)).toBe('no roll')
    expect(rollsWords(1)).toBe('1 roll')
    expect(rollsWords(2)).toBe('2 rolls')
    expect(tradeMoment('2026-12-15T03:45:04Z')).toBe('Tue 15 Dec 09:15:04')
  })

  it('how it began (rule E1)', () => {
    expect(openedWords('entry', 'long')).toBe('Entered Long')
    expect(openedWords('reverse', 'short')).toBe('Reversed from Long')
    expect(openedWords('position_taken', 'long')).toBe('Taken by Check positions')
  })
})

describe('a run’s results card (rule E5)', () => {
  it('its open trade now or at the close, what it does, or when it stopped', () => {
    expect(resultNow(RESULTS[0]!, true)).toEqual({ kind: 'open', head: 'Open trade 4, Long:', pnl: '118618.50', tail: 'at the close' })
    expect(resultNow(RESULTS[0]!, false)).toMatchObject({ tail: 'now' })
    expect(resultNow(RESULTS[2]!, true)).toEqual({ kind: 'words', text: 'Holds nothing · paused, margin short' })
    expect(resultNow(RESULTS[3]!, true)).toEqual({ kind: 'words', text: 'Stopped Thu 10 Dec · max loss' })
    expect(resultNow(runResult({ has_open_trade: false, open_trade: null, now_words: 'Flat' }), true)).toEqual({ kind: 'words', text: 'Holds nothing' })
    expect(resultNow(runResult({ has_open_trade: false, open_trade: null, now_words: 'Paused by you', status: 'paused' }), true)).toEqual({ kind: 'words', text: 'Holds nothing · paused by you' })
    expect(resultNow(runResult({ has_open_trade: false, open_trade: null, now_words: '', status: 'stopped', stopped_at: null }), true)).toEqual({ kind: 'words', text: 'Stopped' })
  })
})

describe('what made a trade’s P&L (rule E6)', () => {
  const detail = tradeDetail()

  it('writes contracts and deals as the preview does', () => {
    expect(legShort('NIFTY 15 Dec 24150 CE')).toBe('CE 24150 15 Dec')
    expect(legShort('BANKNIFTY 29 Dec 54400 PE')).toBe('PE 54400 29 Dec')
    expect(legShort('something else')).toBe('something else')
    expect(dealsWords(detail.steps[0]!.legs)).toBe('CE 24150 15 Dec bought at 141.20 (best ask), PE sold at 124.65 (best bid)')
    expect(lotsPhrase(detail.steps[0]!.legs[0])).toBe('46 lots as 27 and 19')
    expect(lotsPhrase({ ...detail.steps[0]!.legs[0]!, order_lots: [] })).toBe('46 lots')
    expect(lotsPhrase({ ...detail.steps[0]!.legs[0]!, lots: null })).toBe('2,990 units')
    expect(lotsPhrase(undefined)).toBeNull()
  })

  it('a roll: the expiring legs bought back or sold, the new legs, what the expiring legs booked', () => {
    const roll = {
      kind: 'roll' as const,
      number: null,
      decisions: [5459],
      at: '2026-12-15T08:00:00Z',
      until: '2026-12-15T08:00:00Z',
      spot: '24306.40',
      margin: null,
      margin_available: null,
      margin_not_known: false,
      booked: '272772.50',
      legs: [
        { contract: 'NIFTY 15 Dec 24250 CE', side: 'sold' as const, lots: 77, order_lots: [], units: 5005, price: '60.85', quote: 'bid' as const, booked: '-353355.00', decision_id: 5459, closes: true, orders: [] },
        { contract: 'NIFTY 15 Dec 24250 PE', side: 'bought' as const, lots: 77, order_lots: [], units: 5005, price: '1.10', quote: 'ask' as const, booked: '626127.50', decision_id: 5459, closes: true, orders: [] },
        { contract: 'NIFTY 22 Dec 24350 CE', side: 'bought' as const, lots: 77, order_lots: [], units: 5005, price: '186.80', quote: 'ask' as const, booked: '0', decision_id: 5459, closes: false, orders: [] },
        { contract: 'NIFTY 22 Dec 24350 PE', side: 'sold' as const, lots: 77, order_lots: [], units: 5005, price: '201.95', quote: 'bid' as const, booked: '0', decision_id: 5459, closes: false, orders: [] },
      ],
    }
    const line = stepLine(roll, { ...detail.trade, direction: 'long' })
    expect(line.key).toBe('Roll')
    expect(line.main).toBe('Rolled to 22 Dec: CE 24250 15 Dec sold at 60.85 (best bid), PE bought back at 1.10 (best ask); CE 24350 22 Dec bought at 186.80 (best ask), PE sold at 201.95 (best bid)')
    expect(line.facts).toEqual(['spot 24,306.40', 'the expiring legs booked +₹2,72,772.50'])
  })

  it('an opening sent without a margin figure says so, on paper and live (y2)', () => {
    const entry = { ...detail.steps[0]!, margin: null, margin_available: null, margin_not_known: true }
    expect(stepLine(entry, detail.trade).facts.at(-1)).toBe('margin not known')
    expect(stepLine({ ...entry, margin_available: '342118.50' }, detail.trade).facts.at(-1)).toBe('margin not known')
  })

  it('a hedge still held when the trade ended', () => {
    const held = { ...detail.steps[1]!, legs: [detail.steps[1]!.legs[0]!], booked: '0' }
    const line = stepLine(held, detail.trade)
    expect(line.when).toBe('Mon 15:15 → held')
    expect(line.main).toBe('PE 23500 22 Dec: bought at 21.30, still held')
    expect(line.facts).toEqual([])
  })

  it('compares amounts to the paisa on their text (standard 5.14)', () => {
    expect(sameAmount('444005.50', '444005.5')).toBe(true)
    expect(sameAmount('-0.01', '0')).toBe(false)
    expect(sameAmount('0.1', '0.10')).toBe(true)
  })
})

describe('the roll log (rule E7)', () => {
  it('a Short’s roll: the expiring CE bought back and PE sold, the new CE sold and PE bought', () => {
    const short = rollRow({ direction: 'short' })
    expect(rollFrom(short)).toEqual({ main: '15 Dec 24250', subs: ['CE bought back 60.85, PE sold 1.10'], booked: '272772.50' })
    expect(rollTo(short)).toEqual({ main: '22 Dec 24350', subs: ['CE sold 186.80, PE bought 201.95', 'chosen again: CE 186.75, PE 202.00, difference 15.25'], booked: null })
  })

  it('a roll not made says why; one under way says its orders are out', () => {
    const notChecked = rollRow({ from: { ...rollRow().from!, call_price: null, put_price: null, booked: null }, to: { ...rollRow().to!, call_price: null, put_price: null }, outcome: 'not_rolled_margin_not_checked', detail: null })
    expect(rollFrom(notChecked).subs).toEqual(['kept: no order sent'])
    expect(rollTo(notChecked).subs).toEqual(['the broker gave no margin figure'])
    const underWay = rollRow({ from: { ...rollRow().from!, call_price: null, put_price: null, booked: null }, outcome: 'under_way' })
    expect(rollFrom(underWay).subs).toEqual(['orders out'])
    expect(rollOutcomeWords({ outcome: 'under_way', trade: 4, failed_order: null, from: null })).toEqual({ tone: 'warning', word: 'Under way', sub: 'orders out' })
    expect(rollOutcomeWords({ outcome: 'not_completed', trade: 4, failed_order: null, from: null }).word).toBe('Roll not completed')
    expect(rollOutcomeWords({ outcome: 'squared_off_rolls_stopped', trade: null, failed_order: null, from: null }).sub).toBe('the trade ends here')
  })

  it('names what made the roll time action', () => {
    expect(triggerWord('timer')).toBe('timer')
    expect(triggerWord('start_up')).toBe('start up')
    expect(triggerWord(null)).toBeNull()
  })
})

describe('a live trade’s steps (9b E4)', () => {
  it('a live leg’s order: its limit and the best price it came from, its try, the broker’s order and trade numbers', () => {
    expect(legOrderWords(legOrder(), true)).toBe('limit 184.30 from the best ask 182.45 + 1%, try 1 of 3, broker order 2190766863, trade 3308927')
    expect(legOrderWords(legOrder({ limit_price: '168.35', best_price: '170.10', room_percent: '1.4', try_number: 2 }), false)).toBe(
      'limit 168.35 from the best bid 170.10 − 1.4%, try 2 of 3, broker order 2190766863, trade 3308927',
    )
    expect(legOrderWords(legOrder({ order_type: 'market', limit_price: null, best_price: null, room_percent: null, try_number: 3, trade_numbers: ['3402117', '3402119', '3402124'] }), true)).toBe(
      'market, try 3 of 3, broker order 2190766863, trades 3402117, 3402119 and 3402124',
    )
    expect(legOrderWords(legOrder({ broker_order_id: null, trade_numbers: [] }), true)).toBe('limit 184.30 from the best ask 182.45 + 1%, try 1 of 3')
  })

  it('a live leg names its orders in place of a quote; one taken from the broker says so', () => {
    const live = tradeLeg({ contract: 'NIFTY 22 Dec 24300 CE', lots: 1, order_lots: [1], units: 65, price: '182.45', quote: 'execution', orders: [legOrder({ try_number: 1 }), legOrder({ order_type: 'market', limit_price: null, best_price: null, room_percent: null, try_number: 2, broker_order_id: '2190766901', trade_numbers: ['3308990'] })] })
    expect(dealsWords([live])).toBe(
      'CE 24300 22 Dec bought at 182.45 (limit 184.30 from the best ask 182.45 + 1%, try 1 of 3, broker order 2190766863, trade 3308927; market, try 2 of 3, broker order 2190766901, trade 3308990)',
    )
    expect(dealsWords([{ ...live, orders: [] }])).toBe('CE 24300 22 Dec bought at 182.45 (the broker’s execution)')
    expect(dealsWords([{ ...live, quote: 'taken', orders: [] }])).toBe('CE 24300 22 Dec bought at 182.45 (taken from the broker)')
  })

  it('the entry with the broker’s margin and what it had available; the exit with each leg’s orders', () => {
    const detail = liveTradeDetail()
    const entry = stepLine(detail.steps[0]!, detail.trade)
    expect(entry.when).toBe('Thu 17 Dec 09:59:03')
    expect(entry.main).toBe(
      'Entered Long: CE 24300 22 Dec bought at 182.45 (limit 184.30 from the best ask 182.45 + 1%, try 1 of 3, broker order 2190766863, trade 3308927), PE sold at 170.10 (limit 168.35 from the best bid 170.10 − 1%, try 1 of 3, broker order 2190766871, trade 3308951), 1 lot',
    )
    expect(entry.facts).toEqual(['spot 24,296.40', 'margin at the broker: ₹1,13,120.00 needed, ₹18,42,310.40 available'])
    const exit = stepLine(detail.steps[1]!, detail.trade)
    expect(exit.main).toBe(
      'Flat message: PE 24300 22 Dec bought back at 157.85 (limit 159.45 from the best ask 157.85 + 1%, try 1 of 3, broker order 2190771240, trade 3315502), CE sold at 195.20 (limit 193.20 from the best bid 195.20 − 1%, try 1 of 3, broker order 2190771251, trade 3315517)',
    )
    expect(exit.facts).toEqual(['spot 24,331.10', 'PE +₹796.25, CE +₹828.75'])
  })

  it('a live trade’s last line says its P&L is before charges (9b A6); a paper trade’s does not', () => {
    const live = tradeTotalWords(liveTradeDetail().trade, liveTrade())
    expect(live.parts).toEqual([{ label: 'legs', value: '1625.00' }])
    expect(live.points).toBe('no hedge · no roll · points +34.70 (spot 24,296.40 to 24,331.10) · before charges: the broker’s contract note shows them')
    expect(tradeTotalWords(tradeDetail().trade, liveTrade({ mode: 'paper' })).points).not.toContain('charges')
  })
})

describe('a live roll an order stopped (9b E5)', () => {
  const failed: FailedOrder = { leg: 'put', side: 'sell', broker_order_id: '2190955107', state: 'rejected', detail: 'Rejected: risk check', try_number: 1, tries_at_most: 3, closing: true }
  const row = rollRow({
    mode: 'live',
    from: { ...rollRow().from!, call_price: '149.60', put_price: null, booked: '3445.00' },
    to: { ...rollRow().to!, expiry: '2026-12-29', strike: '24400', call_price: null, put_price: null, chosen_call: null, chosen_put: null, difference: null },
    outcome: 'not_completed',
    failed_order: failed,
  })

  it('names the order and what the broker said, what became of the run with the leg it still holds, and the alert', () => {
    // a closing order that fails: the run needs attention (brief ALG-9 C6)
    expect(rollOutcomeWords(row)).toEqual({
      tone: 'destructive',
      word: 'Not completed: an order failed',
      sub: 'broker order 2190955107: “Rejected: risk check” · the run needs attention, holding the 15 Dec PE, which expires today · alert',
    })
    // an opening order that fails after both legs closed: the run pauses (its lone new leg squared off)
    const bothClosed = { ...row, from: rollRow().from, failed_order: { ...failed, closing: false } }
    expect(rollOutcomeWords(bothClosed).sub).toBe('broker order 2190955107: “Rejected: risk check” · the run paused · alert')
  })

  it('the leg that closed and what it booked, the order that did not, and nothing opened', () => {
    expect(rollFrom(row)).toEqual({ main: '15 Dec 24250', subs: ['CE sold 149.60; the PE buy back was rejected'], booked: '3445.00', bookedOn: 'on the CE' })
    expect(rollFrom({ ...row, direction: 'short' })).toEqual({ main: '15 Dec 24250', subs: ['CE bought back 149.60; the PE sale was rejected'], booked: '3445.00', bookedOn: 'on the CE' })
    expect(rollFrom({ ...row, failed_order: { ...failed, state: 'cancelled' } }).subs).toEqual(['CE sold 149.60; the PE buy back was not filled'])
    expect(rollFrom({ ...row, outcome: 'under_way', failed_order: null }).subs).toEqual(['CE sold 149.60; the PE buy back is out'])
    expect(rollTo(row)).toEqual({ main: '29 Dec 24400', subs: ['nothing opened'], booked: null })
  })

  it('the expiring legs closed and one new leg opened before the other’s order failed', () => {
    const opened = { ...row, direction: 'short' as const, from: rollRow().from, to: { ...row.to!, put_price: '158.40' }, failed_order: { ...failed, leg: 'call' as const, state: 'not_found', broker_order_id: null, detail: null, closing: false } }
    expect(rollFrom(opened).subs).toEqual(['CE bought back 60.85, PE sold 1.10'])
    expect(rollTo(opened)).toEqual({ main: '29 Dec 24400', subs: ['PE bought 158.40; the CE sale was not found at the broker'], booked: null })
  })

  it('each state of the failed order in words', () => {
    expect(failedOrderWords(failed)).toBe('broker order 2190955107: “Rejected: risk check”')
    expect(failedOrderWords({ ...failed, detail: null })).toBe('broker order 2190955107: rejected')
    expect(failedOrderWords({ ...failed, state: 'not_found', broker_order_id: null, detail: null })).toBe('the put sale: not at the broker by its tag')
    expect(failedOrderWords({ ...failed, state: 'not_sent', broker_order_id: null, detail: 'the session had ended' })).toBe('the put sale was not sent: the session had ended')
    expect(failedOrderWords({ ...failed, leg: 'call', side: 'buy', state: 'cancelled', detail: null, try_number: 3 })).toBe('broker order 2190955107: not filled after try 3 of 3')
  })
})
