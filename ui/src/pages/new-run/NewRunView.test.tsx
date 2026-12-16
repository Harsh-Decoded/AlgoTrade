// New strategy run in the states of the approved preview (brief ALG-8 A1-A12, PICK 38; docs/design/screens/
// new-strategy-run): ready to start, fields to fix, cannot start without paper money, the panel loading or not worked
// out, and the database lost; also the form's first values, the strategies an instrument offers and Start a copy.
// Drawn from plain values with React's own server renderer (the Start run… dialog is seen in the screenshots). Sample
// values only.
import { renderToStaticMarkup } from 'react-dom/server'
import { describe, expect, it } from 'vitest'
import type { FieldOptions, RunValues } from '@/components/app/runFields'
import type { RunPlan } from '@/lib/engine/types'
import { accountView, emaBandView, strategyView, trendView } from '@/test/rows'
import { runCard } from '@/test/runs'
import { NewRunScreen, copyValues, startingValues, strategiesFor, type NewRunScreenProps } from './NewRunPage'

const ENTITY: Record<string, string> = { lt: '<', gt: '>', amp: '&', quot: '"', '#x27': "'" }
const textOf = (html: string) =>
  html
    .replace(/<[^>]+>/g, ' ')
    .replace(/\s+/g, ' ')
    .replace(/&(lt|gt|amp|quot|#x27);/g, (_, name: string) => ENTITY[name]!)

const nothing = () => undefined
const ACCOUNT = accountView()
const STRATEGIES = [strategyView(), emaBandView(), trendView()]

const options = (over: Partial<FieldOptions> = {}): FieldOptions => ({
  accounts: [ACCOUNT],
  strategies: STRATEGIES,
  instruments: [
    { exchange: 'NSE', name: 'NIFTY' },
    { exchange: 'NSE', name: 'BANKNIFTY' },
  ],
  lotSize: 65,
  ...over,
})

/** NIFTY ADC TF #3, 10 lots, ₹50,000 max loss, the plan's defaults otherwise. */
const values = (over: Partial<RunValues> = {}): RunValues => ({
  ...startingValues(ACCOUNT.account_id, ['NSE:NIFTY', 'NSE:BANKNIFTY'], STRATEGIES),
  label: 'NIFTY ADC TF #3',
  lots: '10',
  maxLoss: '50,000',
  ...over,
})

/** The panel as the engine works it out at 11:24:31 on the 15 Dec expiry day, everything ready. */
const plan = (over: Partial<RunPlan> = {}): RunPlan => ({
  suggested_label: 'NIFTY ADC TF #3',
  lot_size: 65,
  strategy: { name: 'ADC TF', candle_minutes: 1, alert_after_secs: 90, square_off_after_secs: 300 },
  will_do: [
    { key: 'quantity', label: 'Quantity', words: '10 lots = 650 units: one order per leg (freeze quantity 1,800 units, 27 lots)', tone: 'ok' },
    { key: 'expiry', label: 'Expiry', words: '22 Dec: today is the 15 Dec expiry, so a new trade uses the next one', tone: 'ok' },
    { key: 'at_start', label: 'At start', words: 'ADC TF says Long: the run enters Long at its first message (about 11:25:01)', tone: 'ok' },
    { key: 'margin', label: 'Margin', words: '₹11,31,200.00 a trade needs now (broker’s calculator) · ₹61,74,871.50 available', tone: 'ok' },
    { key: 'timed', label: 'Timed', words: '15:15 buy hedge, PE about 3% below spot, 22 Dec · Wed 09:16 sell it · Tue 22 Dec 13:30 roll', tone: 'ok' },
    { key: 'prices', label: 'Prices', words: '3 more Market Data subscriptions: fits', tone: 'ok' },
  ],
  waits_title: 'Nothing: it can start now',
  waits: [
    { key: 'market_data', done: true, words: 'Market Data connected, today’s list in use' },
    { key: 'login', done: true, words: 'CLIENT-04 logged in today' },
    { key: 'paper_money', done: true, words: 'Paper money for CLIENT-04: ₹61,74,871.50 available' },
  ],
  cannot_start: [],
  worked_out_at: '2026-12-15T05:54:31Z',
  ...over,
})

function draw(over: Partial<NewRunScreenProps> = {}) {
  const html = renderToStaticMarkup(
    <NewRunScreen
      values={values()}
      set={nothing}
      errors={{}}
      onLeave={nothing}
      options={options()}
      plan={plan()}
      planError={null}
      onRetryPlan={nothing}
      timesFrom="ADC TF"
      labelSuggested
      dbDown={false}
      onCancel={nothing}
      onStart={nothing}
      {...over}
    />,
  )
  return { html, text: textOf(html) }
}

/** Whether the button with these words is disabled (its own attribute, not a class that styles the disabled state). */
const isDisabled = (html: string, words: string) => {
  const tag = html.match(new RegExp(`<button([^>]*)>(?:(?!</button>).)*${words}`))
  if (!tag) throw new Error(`no button with “${words}”`)
  return /\sdisabled=""/.test(tag[1]!)
}

describe('New strategy run', () => {
  it('ready: the settings in the plan’s order with its defaults, and what the run will do and waits for', () => {
    const { html, text } = draw()
    expect(text).toContain('New strategy run')
    expect(text).toContain('In the plan’s order, with its defaults')
    expect(text).toContain('Suggested from the instrument and strategy')
    expect(text).toContain('lots = 650 units')
    expect(text).toContain('NIFTY lot size today: 65')
    expect(text).toContain('If ADC TF is already Long or Short at start')
    expect(text).toContain('From ADC TF')
    expect(text).toContain('Live comes with its own brief')
    expect(html).toContain('value="15:15"')
    expect(html).toContain('value="09:16"')
    expect(html).toContain('value="13:30"')
    expect(html).toContain('value="3.0"')
    expect(text).toContain('What this run will do Worked out now from today’s list and prices')
    expect(text).toContain('22 Dec: today is the 15 Dec expiry, so a new trade uses the next one')
    expect(text).toContain('What it waits for Nothing: it can start now')
    expect(text).toContain('Without Market Data or the login it can still start; it then waits and says what for.')
    expect(isDisabled(html, 'Start run…')).toBe(false)
    // the instrument offers only the strategies with an alert row for it, never a retired one
    expect(text).toContain('ADC TF')
    expect(text).toContain('EMA Band')
    expect(text).not.toContain('TREND 15')
  })

  it('fields to fix: each says how, next to it, and the footer counts them', () => {
    const { text } = draw({
      values: values({ lots: '0', rollAt: '15:45' }),
      errors: { lots: 'Use a whole number of lots from 1 to 1,000.', roll_at: 'Use a whole minute from 09:16 to 15:29 IST.' },
    })
    expect(text).toContain('Use a whole number of lots from 1 to 1,000.')
    expect(text).toContain('Use a whole minute from 09:16 to 15:29 IST.')
    expect(text).toContain('2 fields to fix')
  })

  it('cannot start without paper money: says why in the footer, offers Set paper money and keeps Start run… off', () => {
    const noMoney = plan({
      waits_title: 'It cannot start without paper money',
      waits: [
        { key: 'market_data', done: true, words: 'Market Data connected, today’s list in use' },
        { key: 'login', done: true, words: 'CLIENT-04 logged in today' },
        { key: 'paper_money', done: false, words: 'Paper money for CLIENT-04' },
      ],
      cannot_start: ['No paper money for CLIENT-04: set it on Paper trading.'],
    })
    const { html, text } = draw({ plan: noMoney })
    expect(text).toContain('No paper money for CLIENT-04: set it on Paper trading.')
    expect(text).toContain('What it waits for It cannot start without paper money')
    expect(text).toContain('Set paper money')
    expect(isDisabled(html, 'Start run…')).toBe(true)
  })

  it('while the panel is worked out, Start run… waits for it', () => {
    const { html, text } = draw({ plan: undefined })
    expect(html).toContain('aria-busy="true"')
    expect(text).toContain('What this run will do')
    expect(isDisabled(html, 'Start run…')).toBe(true)
  })

  it('says when the panel cannot be worked out, with Retry', () => {
    const { html, text } = draw({ plan: undefined, planError: new Error('The engine did not answer') })
    expect(text).toContain('Could not work out what the run will do The engine did not answer')
    expect(text).toContain('Retry')
    expect(isDisabled(html, 'Start run…')).toBe(true)
  })

  it('the database lost: dimmed, and nothing can start', () => {
    const { html } = draw({ dbDown: true })
    expect(html).toContain('opacity-60')
    expect(isDisabled(html, 'Start run…')).toBe(true)
  })
})

describe('the form’s values', () => {
  it('starts from the plan’s defaults, the header’s account and the first picked instrument’s first strategy', () => {
    expect(startingValues(ACCOUNT.account_id, ['NSE:NIFTY', 'NSE:BANKNIFTY'], STRATEGIES)).toEqual({
      label: '',
      accountId: ACCOUNT.account_id,
      lots: '',
      maxLoss: '',
      startSetting: 'enter_at_once',
      alertAfter: '1 min 30 s',
      squareOffAfter: '5 min',
      strategyId: strategyView().strategy_id,
      hedgeOn: true,
      hedgeDistance: '3.0',
      hedgeBuyAt: '15:15',
      hedgeSellAt: '09:16',
      rollAt: '13:30',
      instrument: 'NSE:NIFTY',
    })
    // BANKNIFTY first: only EMA Band has an alert row for it, with its own missing-signal times
    const bank = startingValues(ACCOUNT.account_id, ['NSE:BANKNIFTY'], STRATEGIES)
    expect([bank.strategyId, bank.alertAfter, bank.squareOffAfter]).toEqual([emaBandView().strategy_id, '11 min', '30 min'])
    // nothing picked, no strategy: empty, for the panel to say what is missing
    const none = startingValues('', [], [])
    expect([none.instrument, none.strategyId, none.alertAfter]).toEqual(['', '', ''])
  })

  it('offers the active strategies with an alert row for the instrument', () => {
    expect(strategiesFor(STRATEGIES, 'NSE:NIFTY').map((s) => s.name)).toEqual(['ADC TF', 'EMA Band'])
    expect(strategiesFor(STRATEGIES, 'NSE:BANKNIFTY').map((s) => s.name)).toEqual(['EMA Band'])
    expect(strategiesFor(STRATEGIES, 'BSE:SENSEX')).toEqual([])
    expect(strategiesFor(STRATEGIES, '')).toEqual([])
  })

  it('Start a copy takes every setting of the stopped run but its label', () => {
    const copy = copyValues(runCard())
    expect(copy).toEqual({
      label: '',
      accountId: runCard().account_id,
      lots: '77',
      maxLoss: '5,00,000',
      startSetting: 'enter_at_once',
      alertAfter: '1 min 30 s',
      squareOffAfter: '5 min',
      strategyId: runCard().strategy_id,
      hedgeOn: true,
      hedgeDistance: '3.0',
      hedgeBuyAt: '15:15',
      hedgeSellAt: '09:16',
      rollAt: '13:30',
      instrument: 'NSE:NIFTY',
    })
  })
})
