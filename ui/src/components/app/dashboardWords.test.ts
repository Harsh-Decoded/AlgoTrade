import { describe, expect, it } from 'vitest'
import { accountView } from '@/test/rows'
import { leg, published, runCard, TODAY } from '@/test/runs'
import { loginsNeeded, runNextWords, scheduleRows, stoppedRunsWords, todayRuns, todayTotal } from './dashboardWords'

const roll = runCard().schedule[0]!
const hedgeBuy = runCard().schedule[1]!

describe('the runs card’s Next column (brief ALG-8 rule I7)', () => {
  it('names the run’s next timed action short, by its time today or its weekday', () => {
    expect(runNextWords(runCard(), TODAY, false)).toBe('13:30 roll to 22 Dec')
    expect(runNextWords(runCard({ schedule: [hedgeBuy] }), TODAY, false)).toBe('15:15 buy hedge')
    const sale = { ...hedgeBuy, at: '2026-12-16T03:46:00Z', kind: 'hedge_sale', what: 'Sell the hedge' }
    expect(runNextWords(runCard({ schedule: [sale] }), TODAY, false)).toBe('Wed 09:16 sell hedge')
    expect(runNextWords(runCard({ schedule: [{ ...roll, waits: true }] }), TODAY, false)).toBe('waiting: roll to 22 Dec')
  })
  it('a roll squares off instead while rolls are stopped (rule F5)', () => {
    expect(runNextWords(runCard(), TODAY, true)).toBe('13:30 square off (rolls stopped)')
  })
  it('a paused run with nothing timed: Resume or Modify; a run that needs attention: Check positions; else a dash', () => {
    expect(runNextWords(runCard({ status: 'paused', schedule: [] }), TODAY, false)).toBe('Resume or Modify')
    expect(runNextWords(runCard({ attention: { code: 'orders_unclear', words: 'Orders unclear' } }), TODAY, false)).toBe('Check positions')
    expect(runNextWords(runCard({ schedule: [] }), TODAY, false)).toBe('—')
  })
})

describe('today’s P&L and the stopped runs', () => {
  const stoppedToday = runCard({ run_id: 's1', status: 'stopped', stopped_at: '2026-12-15T06:10:00Z' })
  const stoppedBefore = runCard({ run_id: 's2', status: 'stopped', stopped_at: '2026-12-11T09:00:00Z' })
  it('counts the runs not stopped and the runs stopped today, whose booked P&L today counts too', () => {
    expect(todayRuns([runCard(), stoppedToday, stoppedBefore], TODAY).map((r) => r.run_id)).toEqual([runCard().run_id, 's1'])
    expect(stoppedRunsWords([runCard(), stoppedToday, stoppedBefore])).toBe('2 stopped runs: see Running strategies')
    expect(stoppedRunsWords([runCard(), stoppedToday])).toBe('1 stopped run: see Running strategies')
    expect(stoppedRunsWords([runCard()])).toBeNull()
  })
  it('adds today’s P&L exactly, and is not known while a run’s is not (rule E6)', () => {
    const second = runCard({ money: { ...runCard().money, today: '74899.50' } })
    expect(todayTotal([runCard(), second])).toBe('557631.75')
    expect(todayTotal([runCard(), runCard({ money: { ...runCard().money, unknown: true } })])).toBeNull()
  })
})

describe('today’s schedule', () => {
  it('every run’s timed actions, soonest first, with the 15:30 close while the market is open and a run is not stopped', () => {
    const rows = scheduleRows(published(), TODAY)
    expect(rows.map((r) => `${r.time} ${r.words}`)).toEqual([
      '13:30 NIFTY ADC TF #1: Roll to 22 Dec: square off 15 Dec 24250, open Long in 22 Dec on a strike chosen again, 77 lots',
      '15:15 NIFTY ADC TF #1: Buy hedge: PE about 3% below spot, 22 Dec, 77 lots',
      '15:30 Market closes: today’s P&L kept',
    ])
    expect(scheduleRows(published({ market_open: false }), TODAY)).toHaveLength(2)
    expect(scheduleRows(published({ runs: [], schedule: [] }), TODAY)).toEqual([])
  })
  it('an action that waits says so instead of a time', () => {
    const rows = scheduleRows(published({ schedule: [{ ...roll, waits: true }], market_open: false }), TODAY)
    expect(rows).toEqual([{ key: `${roll.run_id}-roll-0`, time: 'waiting', words: `NIFTY ADC TF #1: ${roll.what}`, waits: true }])
  })
})

describe('a client account whose runs wait for today’s login', () => {
  const needs = accountView({ account_id: runCard().account_id, state: { state: 'log_in_needed' } })
  it('names the account, how many of its runs wait, and the hedge sale they would miss', () => {
    const hedged = runCard({ positions: [...runCard().positions, leg({ kind: 'hedge', contract: 'NIFTY 15 Dec 23500 PE', option: 'PE' })] })
    const second = runCard({ run_id: 'r2', label: 'NIFTY EMA Band #1' })
    expect(loginsNeeded([needs], [hedged, second])).toEqual([
      { accountId: needs.account_id, name: 'CLIENT-04', title: 'CLIENT-04 needs today’s login', body: 'Its 2 runs send no order until then, not even the 09:16 hedge sale.' },
    ])
    expect(loginsNeeded([needs], [runCard()])[0]!.body).toBe('Its run sends no order until then.')
  })
  it('says nothing for an account logged in, or one with no run that is not stopped', () => {
    expect(loginsNeeded([accountView({ account_id: runCard().account_id })], [runCard()])).toEqual([])
    expect(loginsNeeded([needs], [runCard({ status: 'stopped', stopped_at: '2026-12-11T09:00:00Z' })])).toEqual([])
  })
})
