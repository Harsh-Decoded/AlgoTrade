import { describe, expect, it } from 'vitest'
import type { SetupFacts } from '@/lib/engine/setup'
import { dashboardSteps, firstRunSteps, setupProgressWords } from './setupWords'

const facts = (over: Partial<SetupFacts> = {}): SetupFacts => ({
  marketDataConnected: true,
  listInUse: true,
  picked: ['NIFTY'],
  alertsArrive: true,
  strategyRow: { strategy: 'ADC TF', instrument: 'NIFTY' },
  account: { accountId: 'a4', name: 'CLIENT-04', loggedIn: false },
  paperMoney: false,
  firstRun: false,
  ...over,
})

describe('the Dashboard’s setup checklist (flow A3; brief ALG-8 PICK 35)', () => {
  it('six steps in the preview’s words, each done or not', () => {
    const steps = dashboardSteps(facts())
    expect(steps.map((s) => `${s.done ? 'done' : 'to do'}: ${s.words}`)).toEqual([
      'done: Market Data connected',
      'done: Today’s instrument list and holiday list, with NIFTY picked',
      'done: TradingView alerts arrive at the alert address',
      'done: A strategy with an alert row: ADC TF on NIFTY',
      'to do: CLIENT-04 logged in today',
      'to do: The first strategy run, with paper money for its account',
    ])
    expect(setupProgressWords(steps)).toBe('4 of 6 done. This card goes once all six are done.')
  })
  it('names what is missing in general words before anything exists', () => {
    const steps = dashboardSteps(facts({ marketDataConnected: false, listInUse: false, picked: [], alertsArrive: false, strategyRow: null, account: null }))
    expect(steps.map((s) => s.words)).toEqual([
      'Market Data connected',
      'Today’s instrument list and holiday list, with an instrument picked',
      'TradingView alerts arrive at the alert address',
      'A strategy with an alert row',
      'A client account, logged in today',
      'The first strategy run, with paper money for its account',
    ])
    expect(steps.every((s) => !s.done)).toBe(true)
  })
  it('lists the picked instruments the way a sentence does', () => {
    expect(dashboardSteps(facts({ picked: ['NIFTY', 'BANKNIFTY'] }))[1]!.words).toBe('Today’s instrument list and holiday list, with NIFTY and BANKNIFTY picked')
    expect(dashboardSteps(facts({ picked: ['NIFTY', 'BANKNIFTY', 'SENSEX'] }))[1]!.words).toBe('Today’s instrument list and holiday list, with NIFTY, BANKNIFTY and SENSEX picked')
    // a list not in use leaves the step to do, whatever is picked
    expect(dashboardSteps(facts({ listInUse: false }))[1]!.done).toBe(false)
  })
})

describe('what the first run needs, on Running strategies', () => {
  it('four steps; paper money is for the header’s client account', () => {
    const steps = firstRunSteps(facts({ account: { accountId: 'a4', name: 'CLIENT-04', loggedIn: true } }))
    expect(steps.map((s) => `${s.done ? 'done' : 'to do'}: ${s.words}`)).toEqual([
      'done: Market Data connected, today’s list in use',
      'done: ADC TF has an alert row for NIFTY',
      'done: CLIENT-04 logged in today',
      'to do: Paper money for CLIENT-04',
    ])
    expect(setupProgressWords(steps)).toBe('3 of 4 done. This card goes once all 4 are done.')
  })
})
