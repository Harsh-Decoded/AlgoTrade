import { describe, expect, it } from 'vitest'
import { liveCard, runCard } from '@/test/runs'
import { changesOf, checkValues, errorsFromEngine, liveOrdersChangeWords, liveOrdersStartWords, toForm, valuesOf, type RunValues } from './runFields'
import { moneyError } from './runsDialogs'

/** NIFTY ADC TF #1's settings as the form shows them (Modify). */
const values = (over: Partial<RunValues> = {}): RunValues => ({ ...valuesOf(runCard()), ...over })

describe('the run form’s own checks (rules A4-A10, PICK 1-6)', () => {
  it('passes the plan’s defaults and a run’s saved settings', () => {
    expect(checkValues(values(), 1)).toEqual({})
    // max loss may be empty: no limit
    expect(checkValues(values({ maxLoss: '' }), 1)).toEqual({})
  })

  it('a label: typed, at most 40 characters, letters, digits, spaces and # - _ . only', () => {
    expect(checkValues(values({ label: '  ' }), 1).label).toBe('Type a label.')
    expect(checkValues(values({ label: 'N'.repeat(41) }), 1).label).toBe('Use at most 40 characters.')
    expect(checkValues(values({ label: 'NIFTY/ADC' }), 1).label).toBe('Use letters, digits, spaces and # - _ . only.')
    expect(checkValues(values({ label: 'NIFTY ADC_TF-2.b #3' }), 1).label).toBeUndefined()
  })

  it('an account, a strategy and an instrument are chosen', () => {
    const errors = checkValues(values({ accountId: '', strategyId: '', instrument: '' }), 1)
    expect([errors.account_id, errors.strategy_id, errors.instrument]).toEqual(['Choose a client account.', 'Choose a strategy.', 'Choose an instrument.'])
  })

  it('whole lots from 1 to 1,000, typed with or without grouping', () => {
    for (const lots of ['0', '1001', '2.5', '-3', 'ten', '']) expect(checkValues(values({ lots }), 1).lots).toBe('Use a whole number of lots from 1 to 1,000.')
    for (const lots of ['1', '1,000', ' 77 ']) expect(checkValues(values({ lots }), 1).lots).toBeUndefined()
  })

  it('max loss in whole rupees above zero', () => {
    for (const maxLoss of ['0', '50000.50', '-1', 'lots']) expect(checkValues(values({ maxLoss }), 1).max_loss).toBe('Leave it empty for no limit, or type whole rupees above zero.')
    expect(checkValues(values({ maxLoss: '5,00,000' }), 1).max_loss).toBeUndefined()
  })

  it('the missing-signal alert comes after more than one candle, at most 120 minutes; the square-off after the alert', () => {
    expect(checkValues(values({ alertAfter: 'soon' }), 1).alert_after_secs).toBe('Such as 1 min 30 s.')
    expect(checkValues(values({ alertAfter: '1 min' }), 1).alert_after_secs).toBe('More than one candle (1 min), at most 120 min.')
    // a 10-minute candle (EMA Band): 10 min is not enough
    expect(checkValues(values({ alertAfter: '10 min', squareOffAfter: '30 min' }), 10).alert_after_secs).toBe('More than one candle (10 min), at most 120 min.')
    expect(checkValues(values({ alertAfter: '121 min', squareOffAfter: '130 min' }), 1).alert_after_secs).toBe('At most 120 min.')
    expect(checkValues(values({ squareOffAfter: '1 min 30 s' }), 1).square_off_after_secs).toBe('Later than the missing-signal alert.')
    expect(checkValues(values({ squareOffAfter: 'later' }), 1).square_off_after_secs).toBe('Such as 5 min.')
    expect(checkValues(values({ squareOffAfter: '121 min' }), 1).square_off_after_secs).toBe('At most 120 min.')
  })

  it('the hedge 0.5% to 10% from spot with one decimal place; bought later than it is sold, inside the session', () => {
    for (const hedgeDistance of ['0.4', '10.5', '3.25', 'far']) expect(checkValues(values({ hedgeDistance }), 1).hedge_distance).toBe('Use 0.5% to 10%, with at most one decimal place.')
    for (const hedgeDistance of ['0.5', '3', '3.0', '3 %', '10']) expect(checkValues(values({ hedgeDistance }), 1).hedge_distance).toBeUndefined()
    const TIMED = 'Use a whole minute from 09:16 to 15:29 IST.'
    expect(checkValues(values({ hedgeBuyAt: '15:30' }), 1).hedge_buy_at).toBe(TIMED)
    expect(checkValues(values({ hedgeSellAt: '09:15' }), 1).hedge_sell_at).toBe(TIMED)
    expect(checkValues(values({ rollAt: '13:3' }), 1).roll_at).toBe(TIMED)
    expect(checkValues(values({ hedgeBuyAt: '09:16', hedgeSellAt: '09:16' }), 1).hedge_buy_at).toBe('The hedge buy time must be later than its sell time.')
    expect(checkValues(values({ rollAt: '15:29' }), 1).roll_at).toBeUndefined()
  })
})

describe('what is sent and what comes back', () => {
  it('sends the numbers as typed and the instrument split; a time it cannot read as -1', () => {
    const form = toForm(values({ label: ' NIFTY ADC TF #2 ', lots: ' 10 ', maxLoss: '', alertAfter: '2 min', squareOffAfter: 'soon' }))
    expect(form).toMatchObject({ label: 'NIFTY ADC TF #2', exchange: 'NSE', instrument: 'NIFTY', lots: '10', max_loss: '', alert_after_secs: 120, square_off_after_secs: -1 })
  })

  it('sends no id for a client account or strategy not chosen yet, so the engine can say what to choose', () => {
    // the panel's "invalid args `form` for command `run_plan`" of 17 Dec: an empty id could not be read as one
    const form = toForm(values({ accountId: '', strategyId: '' }))
    expect([form.account_id, form.strategy_id]).toEqual([null, null])
    expect(toForm(values())).toMatchObject({ account_id: runCard().account_id, strategy_id: runCard().strategy_id })
  })

  it('puts the engine’s answer next to the form’s fields', () => {
    expect(errorsFromEngine({ exchange: 'Pick it on Instruments first.', lots: 'Too many lots.' })).toEqual({ instrument: 'Pick it on Instruments first.', lots: 'Too many lots.' })
    expect(errorsFromEngine(undefined)).toEqual({})
  })
})

describe('Modify’s list of changes (rule F2)', () => {
  it('names each changed setting, before and after, in the form’s order', () => {
    const after = values({ lots: '60', maxLoss: '', alertAfter: '2 min', hedgeOn: false, rollAt: '13:45' })
    expect(changesOf(values(), after, 65, 'ADC TF')).toEqual([
      { name: 'Quantity', before: '77 lots (5,005 units)', after: '60 lots (3,900 units)' },
      { name: 'Max loss', before: '₹5,00,000', after: 'no limit' },
      { name: 'Missing-signal alert after', before: '1 min 30 s', after: '2 min' },
      { name: 'Overnight hedge', before: 'On', after: 'Off' },
      { name: 'Roll time on expiry day', before: '13:30', after: '13:45' },
    ])
  })

  it('a value typed differently but the same is no change', () => {
    expect(changesOf(values(), values({ alertAfter: '90 s', maxLoss: '500000', hedgeDistance: '3', lots: '077' }), 65, 'ADC TF')).toEqual([])
  })

  it('names the start setting after the strategy, and the hedge times only while the hedge is on', () => {
    const after = values({ startSetting: 'wait_for_new_side', hedgeDistance: '2.5', hedgeBuyAt: '15:10' })
    expect(changesOf(values(), after, null, 'ADC TF')).toEqual([
      { name: 'If ADC TF is already Long or Short at start', before: 'On: enter at once', after: 'Off' },
      { name: 'Distance from spot', before: '3.0%', after: '2.5%' },
      { name: 'Hedge bought at', before: '15:15', after: '15:10' },
    ])
  })
})

describe('how a live run’s orders go, in its confirmations (brief ALG-9 B9; ALG-23 L2 to L4)', () => {
  const live = (over: Partial<RunValues> = {}): RunValues => ({ ...valuesOf(liveCard()), ...over })

  it('a Limit run: its own room, the new best price, then once more with 2% room', () => {
    expect(liveOrdersStartWords(live())).toBe('Limit, up to 1% from the best price · not filled in 10 s: again at the new best price (1 time), then once more up to 2% from it · NRML, for the day')
    expect(liveOrdersChangeWords(live())).toBe('Limit, 1% room · not filled in 10 s: again at the new best price once, then once more with 2% room')
    const none = live({ liveRetriesAtBest: '0', liveLimitRoom: '0' })
    expect(liveOrdersStartWords(none)).toBe('Limit at the best price · not filled in 10 s: once more, up to 2% from the new best price · NRML, for the day')
    expect(liveOrdersChangeWords(none)).toBe('Limit at the best price · not filled in 10 s: once more with 2% room')
  })

  it('the last try keeps the run’s own room when that is larger than 2%', () => {
    expect(liveOrdersChangeWords(live({ liveLimitRoom: '3.5', liveRetriesAtBest: '2' }))).toBe('Limit, 3.5% room · not filled in 10 s: again at the new best price 2 times, then once more with 3.5% room')
  })

  it('a Market run: a limit with 2% room, whatever room its form still shows, then once more', () => {
    const market = live({ liveOrderType: 'market', liveLimitRoom: '3.5' })
    expect(liveOrdersStartWords(market)).toBe('Market, sent as a limit up to 2% from the best price · not filled in 10 s: once more the same way · NRML, for the day')
    expect(liveOrdersChangeWords(market)).toBe('Market (limit with 2% room) · not filled in 10 s: once more')
  })
})

describe('paper money (rule E9)', () => {
  it('whole rupees above zero, typed with grouping or the rupee sign', () => {
    for (const text of ['2,00,00,000', '₹20000000', '₹ 2,00,00,000', ' 500000 ']) expect(moneyError(text)).toBeNull()
    for (const text of ['', '0', '1000.50', '-5', 'a lot']) expect(moneyError(text)).toBe('Type whole rupees above zero.')
  })
})
