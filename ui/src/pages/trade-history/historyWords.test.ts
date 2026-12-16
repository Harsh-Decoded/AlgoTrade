import { describe, expect, it } from 'vitest'
import { dealsWords, lastedWords, legShort, lotsPhrase, openedWords, resultNow, rollFrom, rollOutcomeWords, rollTo, rollsWords, sameAmount, stepLine, tradeMoment, triggerWord } from './historyWords'
import { RESULTS, rollRow, runResult, tradeDetail } from '@/test/records'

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
      booked: '272772.50',
      legs: [
        { contract: 'NIFTY 15 Dec 24250 CE', side: 'sold' as const, lots: 77, order_lots: [], units: 5005, price: '60.85', quote: 'bid' as const, booked: '-353355.00', decision_id: 5459, closes: true },
        { contract: 'NIFTY 15 Dec 24250 PE', side: 'bought' as const, lots: 77, order_lots: [], units: 5005, price: '1.10', quote: 'ask' as const, booked: '626127.50', decision_id: 5459, closes: true },
        { contract: 'NIFTY 22 Dec 24350 CE', side: 'bought' as const, lots: 77, order_lots: [], units: 5005, price: '186.80', quote: 'ask' as const, booked: '0', decision_id: 5459, closes: false },
        { contract: 'NIFTY 22 Dec 24350 PE', side: 'sold' as const, lots: 77, order_lots: [], units: 5005, price: '201.95', quote: 'bid' as const, booked: '0', decision_id: 5459, closes: false },
      ],
    }
    const line = stepLine(roll, { ...detail.trade, direction: 'long' })
    expect(line.key).toBe('Roll')
    expect(line.main).toBe('Rolled to 22 Dec: CE 24250 15 Dec sold at 60.85 (best bid), PE bought back at 1.10 (best ask); CE 24350 22 Dec bought at 186.80 (best ask), PE sold at 201.95 (best bid)')
    expect(line.facts).toEqual(['spot 24,306.40', 'the expiring legs booked +₹2,72,772.50'])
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
    expect(rollTo(notChecked).subs).toEqual(['the broker’s margin calculator did not answer'])
    const underWay = rollRow({ from: { ...rollRow().from!, call_price: null, put_price: null, booked: null }, outcome: 'under_way' })
    expect(rollFrom(underWay).subs).toEqual(['orders out'])
    expect(rollOutcomeWords('under_way', 4)).toEqual({ tone: 'warning', word: 'Under way', sub: 'orders out' })
    expect(rollOutcomeWords('not_completed', 4).word).toBe('Roll not completed')
    expect(rollOutcomeWords('squared_off_rolls_stopped', null).sub).toBe('the trade ends here')
  })

  it('names what made the roll time action', () => {
    expect(triggerWord('timer')).toBe('timer')
    expect(triggerWord('start_up')).toBe('start up')
    expect(triggerWord(null)).toBeNull()
  })
})
