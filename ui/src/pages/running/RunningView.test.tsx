// Running strategies in the states of the approved preview (brief ALG-8 I1-I5, F1-F4; docs/design/screens/
// running-strategies): opening, could not read, no runs yet with what the first one needs, a run holding Long, paused,
// needing attention, new orders stopped, the database lost and a stopped run; also the steps Modify names. Drawn from
// plain values with React's own server renderer, so no browser is needed (the dialogs are seen in the screenshots).
// Sample values only.
import { renderToStaticMarkup } from 'react-dom/server'
import { describe, expect, it } from 'vitest'
import { brand } from '@/lib/brand'
import type { RunPlan } from '@/lib/engine/types'
import type { SetupStep } from '@/components/app/setupWords'
import { NOW, TODAY, eventLine, leg, liveCard, published, runCard } from '@/test/runs'
import type { RunActions } from './detail'
import { modifySteps } from './ModifyDialog'
import { RunningScreen, pickedRun, type RunningScreenProps } from './RunningPage'

const ENTITY: Record<string, string> = { lt: '<', gt: '>', amp: '&', quot: '"', '#x27': "'" }
const textOf = (html: string) =>
  html
    .replace(/<[^>]+>/g, ' ')
    .replace(/\s+/g, ' ')
    .replace(/&(lt|gt|amp|quot|#x27);/g, (_, name: string) => ENTITY[name]!)

const nothing = () => undefined
const actions: RunActions = {
  pause: nothing,
  resume: async () => undefined,
  modify: nothing,
  stop: nothing,
  checkPositions: nothing,
  startCopy: nothing,
  open: nothing,
  openChain: nothing,
}

function draw(over: Partial<RunningScreenProps> = {}) {
  const html = renderToStaticMarkup(
    <RunningScreen
      published={published()}
      events={[eventLine()]}
      eventsError={null}
      error={null}
      dbDown={false}
      today={TODAY}
      now={NOW}
      selected={null}
      firstRun={null}
      onSelect={nothing}
      onNew={nothing}
      onRetry={nothing}
      onRetryEvents={nothing}
      onStep={nothing}
      actions={actions}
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

describe('Running strategies', () => {
  it('opens with the list and the run loading', () => {
    const { html, text } = draw({ published: undefined, events: undefined })
    expect(text).toContain('Running strategies')
    expect(html).toContain('aria-busy="true"')
    expect(text).not.toContain('Could not read')
  })

  it('says when the runs cannot be read, with Retry and the trace id', () => {
    const { html, text } = draw({ published: undefined, error: new Error('The engine did not answer') })
    expect(text).toContain('Could not read the strategy runs The engine did not answer')
    expect(text).toContain('Retry')
    expect(html).not.toContain('aria-busy="true"')
  })

  it('no runs yet: says what a run is and what the first one needs, with a button to each step still to do', () => {
    const steps: SetupStep[] = [
      { key: 'market', done: true, words: 'Market Data connected, today’s list in use' },
      { key: 'strategy', done: true, words: 'ADC TF has an alert row for NIFTY' },
      { key: 'login', done: false, words: 'CLIENT-04 logged in today' },
      { key: 'paper_money', done: false, words: 'Paper money for CLIENT-04' },
    ]
    const { text } = draw({ published: published({ runs: [], schedule: [] }), firstRun: steps })
    expect(text).toContain('No strategy runs yet')
    expect(text).toContain('A run follows one strategy’s alerts on one instrument for one client account, on paper.')
    expect(text).toContain('ADC TF has an alert row for NIFTY')
    expect(text).toContain('CLIENT-04 logged in today : to do Log in')
    expect(text).toContain('Paper money for CLIENT-04 : to do Set paper money')
    // a step done has no button
    expect(text).toContain('Market Data connected, today’s list in use : done ADC TF')
    expect(text).toContain('New strategy run')
  })

  it('a run holding Long: its head, signal, money, schedule, both legs with no hedge yet, and the event log', () => {
    const { html, text } = draw()
    expect(text).toContain('NIFTY ADC TF #1')
    expect(text).toContain('ADC TF on NIFTY · CLIENT-04 · 77 lots (5,005 units)')
    expect(text).toContain('Pause signals')
    expect(text).toContain('Modify')
    expect(text).toContain('Stop & square off')
    expect(text).not.toContain('Resume')
    // nothing needs saying: no banner
    expect(html).not.toContain('role="alert"')
    expect(text).toContain('Signal')
    expect(text).toContain('Last message')
    expect(text).toContain('Start setting')
    expect(text).toContain('P&L since start')
    expect(text).toContain('Booked since start')
    expect(text).toContain('Points since entry')
    expect(text).toContain('Scheduled')
    expect(text).toContain('Today 13:30 Roll to 22 Dec: square off 15 Dec 24250, open Long in 22 Dec on a strike chosen again, 77 lots')
    expect(text).toContain('Call leg NIFTY 15 Dec 24250 CE')
    expect(text).toContain('Put leg NIFTY 15 Dec 24250 PE')
    expect(text).toContain('Hedge None now · next bought at 15:15')
    expect(text).toContain('Open P&L')
    expect(text).toContain('Long: nothing to do')
    expect(text).toContain('D-5252')
  })

  it('the list says each run’s lots with Indian grouping, one lot as “1 lot”', () => {
    const one = runCard({ run_id: '0193f5a2-0000-7000-8000-000000000002', run_number: 2, label: 'NIFTY ADC TF #2', lots: 1 })
    const many = runCard({ run_id: '0193f5a2-0000-7000-8000-000000000003', run_number: 3, label: 'NIFTY ADC TF #3', lots: 1000 })
    const { text } = draw({ published: published({ runs: [one, many] }) })
    expect(text).toContain('NIFTY ADC TF #2 1 lot ')
    expect(text).not.toContain('1 lots')
    expect(text).toContain('NIFTY ADC TF #3 1,000 lots')
  })

  it('never shows a position as held while its orders are out (addendum F.7)', () => {
    const opening = runCard({
      state: 'entering_short',
      state_words: 'Entering Short (waiting for fills)',
      positions: [leg({ kind: 'put_leg', contract: 'NIFTY 22 Dec 24300 PE', option: 'PE', expiry: '2026-12-22', strike: '24300', average_price: null, last_price: '118.40', pnl: null, waiting: true })],
    })
    const { text } = draw({ published: published({ runs: [opening] }) })
    expect(text).toContain('Entering Short: waiting for fills')
    expect(text).toContain('Buying')
    expect(text).toContain('no fill yet')
  })

  it('Market Data down: each LTP as last seen with its time, every P&L unknown (known issue K-39)', () => {
    const seen = { last_price: null, pnl: null, seen_at: '2026-12-15T05:53:12Z' }
    const down = runCard({
      money: { ...runCard().money, open: null, trade: null, since_start: null, today: null, unknown: true },
      positions_open: null,
      positions: [leg({ ...seen, seen_price: '71.25' }), leg({ ...seen, kind: 'put_leg', contract: 'NIFTY 15 Dec 24250 PE', option: 'PE', side: 'sold', average_price: '125.85', seen_price: '9.10' })],
    })
    const { text } = draw({ published: published({ runs: [down] }) })
    expect(text).toContain('LTP as last seen: P&L unknown')
    expect(text).toContain('71.25 · 11:23:12')
    expect(text).toContain('9.10 · 11:23:12')
    expect(text).not.toContain('—')
  })

  it('paused by you: an amber banner, and Resume in place of Pause signals', () => {
    const paused = runCard({ status: 'paused', status_reason: 'by_owner', status_words: 'Paused by you' })
    const { html, text } = draw({ published: published({ runs: [paused] }) })
    expect(text).toContain('Paused by you Messages are logged and not followed')
    expect(html).toContain('role="status"')
    expect(text).toContain('Resume')
    expect(text).not.toContain('Pause signals')
    expect(text).toContain('Off while paused')
    expect(isDisabled(html, 'Resume')).toBe(false)
    // holding nothing, as the approved preview's margin-short run: nothing is timed
    const empty = runCard({ ...paused, state: 'flat', positions: [], schedule: [] })
    expect(draw({ published: published({ runs: [empty] }) }).text).toContain('Scheduled Times from this run’s settings — Nothing scheduled: it holds nothing')
  })

  it('needs attention: red, with Check positions; Pause and Modify wait until the positions are checked', () => {
    const attention = runCard({
      state: 'needs_attention',
      state_words: 'Needs attention',
      attention: { code: 'ledger_differs', words: 'the record and the paper ledger differ' },
      schedule: [],
    })
    const { html, text } = draw({ published: published({ runs: [attention] }) })
    expect(text).toContain('Needs attention: the record and the paper ledger differ')
    expect(text).toContain('Check positions')
    expect(html).toContain('role="alert"')
    expect(isDisabled(html, 'Pause signals')).toBe(true)
    expect(isDisabled(html, 'Modify')).toBe(true)
    // Stop & square off stays possible
    expect(isDisabled(html, 'Stop &amp; square off')).toBe(false)
    expect(text).toContain('Timers are off until the positions are checked')
  })

  it('new orders stopped: the banner over the page says what still runs', () => {
    const { text } = draw({ published: published({ switch: { new_orders: 'stopped', hedge_buys_run: true, rolls_run: false, since: '2026-12-15T05:56:40Z' } }) })
    expect(text).toContain('New orders stopped since 11:26:40')
    expect(text).toContain('Nothing new opens on any run. Rolls are stopped too; hedge buys still run. Closing still happens.')
  })

  it('the database lost: the last figures stay, dimmed, with no action that writes', () => {
    const { html, text } = draw({ dbDown: true })
    expect(text).toContain('The database is not reachable: not updating since 11:24:31')
    expect(text).toContain(`${brand.product} tries again every 5 seconds.`)
    expect(text).not.toContain('Pause signals')
    expect(text).not.toContain('Stop & square off')
    expect(isDisabled(html, 'New strategy run')).toBe(true)
    expect(html).toContain('opacity-60')
    // the figures are still there
    expect(text).toContain('Call leg NIFTY 15 Dec 24250 CE')
  })

  it('a stopped run sits under its own heading; picked, it offers Start a copy and holds nothing', () => {
    const stopped = runCard({
      run_id: 'r2',
      run_number: 2,
      label: 'NIFTY ADC TF #2',
      status: 'stopped',
      status_reason: 'by_owner',
      status_words: 'Stopped by you',
      state: 'flat',
      state_words: 'Flat',
      stopped_at: '2026-12-14T09:58:00Z',
      positions: [],
      schedule: [],
      money: { ...runCard().money, has_trade: false, trade: null, open: '0', points_since_entry: null },
    })
    const { text } = draw({ published: published({ runs: [runCard(), stopped] }), selected: 'r2' })
    expect(text).toContain('Stopped NIFTY ADC TF #2')
    expect(text).toContain('Stopped Mon 14 Dec · by you')
    // beside its name, when it stopped (approved preview)
    expect(text).toContain('NIFTY ADC TF #2 PAPER Stopped Mon 14 Dec 15:28:00 · by you')
    expect(text).toContain('Start a copy')
    expect(text).not.toContain('Pause signals')
    expect(text).toContain('Holds nothing. Its records stay here; Start a copy opens New strategy run filled from it.')
    expect(text).toContain('Nothing: the run is stopped')
  })

  it('picks the run named in the URL or by a click, else the first one', () => {
    const second = runCard({ run_id: 'r2', label: 'BANKNIFTY EMA Band #1' })
    const runs = published({ runs: [runCard(), second] })
    expect(pickedRun(runs, 'r2')?.label).toBe('BANKNIFTY EMA Band #1')
    expect(pickedRun(runs, null)?.label).toBe('NIFTY ADC TF #1')
    // a run that is not there (any more) falls back to the first
    expect(pickedRun(runs, 'gone')?.label).toBe('NIFTY ADC TF #1')
    expect(pickedRun(published({ runs: [] }), null)).toBeNull()
    expect(pickedRun(undefined, 'r2')).toBeNull()
  })
})

describe('Running strategies: an opening without a margin figure (brief ALG-19)', () => {
  it('y2 the event log says margin not known and why, in amber', () => {
    const detail = 'margin not known, the broker refused the margin check: Request Failed (e-calculatemargin-0003)'
    const entering = eventLine({ event: 'run.entering_long', reason: null, words: 'Entering Long', detail, detail_tone: 'warn' })
    const { text, html } = draw({ events: [entering] })
    expect(text).toContain(`Entering Long ${detail}`)
    expect(html).toContain(`text-warning">${detail}<`)
  })
})

describe('Running strategies: a live run (brief ALG-9 G1)', () => {
  const liveEvents = [
    eventLine({
      at: '2026-12-15T04:29:02Z',
      decision_id: 5101,
      event: 'live.order',
      reason: 'filled',
      tone: 'ok',
      words: 'Sell PE 24300 22 Dec',
      detail: '1 lot, limit 146.75 (best bid 148.25) · broker order 2190766871 · filled at 148.20, trade 7104',
    }),
    eventLine({
      at: '2026-12-15T04:29:01Z',
      decision_id: 5101,
      event: 'live.order',
      reason: 'filled',
      tone: 'ok',
      words: 'Buy CE 24300 22 Dec',
      detail: '1 lot, limit 166.55 (best ask 164.90) · broker order 2190766863 · filled at 164.90, trade 7103',
    }),
  ]

  it('says LIVE and at the broker, with its orders’ way, the match with the broker, what the broker holds and its orders in the event log', () => {
    const card = liveCard()
    const { text } = draw({ published: published({ runs: [card, runCard()], live_switch: { on: true, since: '2026-12-15T04:20:00Z' } }), events: liveEvents })
    expect(text).toContain('Strategy runs NIFTY ADC TF #2 1 lot LIVE Long')
    expect(text).toContain('NIFTY ADC TF #1 77 lots PAPER Long')
    expect(text).toContain('at the broker')
    expect(text).toContain('Broker match Matches the broker · 11:24:00')
    expect(text).toContain('checked every minute in market hours against CLIENT-04’s positions')
    expect(text).toContain('Live orders Limit 1% · not filled in 10 s: 1 try at the new best price, then 1 with 2% room')
    expect(text).toContain('At the broker')
    expect(text).toContain('Messages, orders at the broker, fills, hedges, matches and alerts, newest first.')
    expect(text).toContain('Sell PE 24300 22 Dec 1 lot, limit 146.75 (best bid 148.25) · broker order 2190766871 · filled at 148.20, trade 7104')
  })

  it('a difference with the broker: needs attention, nothing new opens, Check positions shows both sides (Q-23)', () => {
    const card = liveCard({
      state: 'needs_attention',
      state_words: 'Needs attention',
      attention: { code: 'broker_differs', words: 'the run’s record and the broker differ' },
      broker_match: { outcome: 'differs', at: '2026-12-15T05:55:02Z', words: 'NIFTY 22 Dec 24300 PE: the runs hold -65, the broker 0' },
      schedule: [],
    })
    const { html, text } = draw({ published: published({ runs: [card] }), events: liveEvents })
    expect(html).toContain('role="alert"')
    expect(text).toContain('Needs attention: the run’s record and the broker differ')
    expect(text).toContain('NIFTY 22 Dec 24300 PE: the runs hold −65, the broker 0 at 11:25:02. Nothing new opens on this run and its timers wait; what it holds is kept as it is.')
    expect(text).toContain('Broker match Differs from the broker · 11:25:02')
    expect(text).toContain('Check positions')
  })

  it('waits for the match with the broker after the login before it sends anything', () => {
    const card = liveCard({ waiting: { code: 'waiting_for_broker_match', words: 'Waiting for the match with the broker’s positions (CLIENT-04)' }, positions: [], broker_match: null })
    const { text } = draw({ published: published({ runs: [card] }), events: [] })
    expect(text).toContain('Waiting for the match with the broker’s positions (CLIENT-04)')
    expect(text).toContain('This live run sends no order until CLIENT-04’s positions at the broker are read and matched with what it holds')
  })
})

describe('Modify’s steps (rule F2)', () => {
  const plan = (over: Partial<RunPlan> = {}): RunPlan => ({
    suggested_label: null,
    lot_size: 65,
    strategy: null,
    will_do: [
      { key: 'expiry', label: 'Expiry', lead: null, words: '22 Dec (weekly)', tone: 'ok' },
      { key: 'at_start', label: 'At start', lead: null, words: 'ADC TF holds Long: it enters Long at once', tone: 'ok' },
    ],
    waits_title: 'Nothing',
    waits: [],
    cannot_start: [],
    worked_out_at: '2026-12-15T05:54:31Z',
    ...over,
  })

  it('names every step for a run holding Long, in the plan’s order', () => {
    expect(modifySteps(runCard(), plan())).toEqual([
      'No new orders for this run from now.',
      'The Long is squared off: the PE is bought back first, then the CE sold, 77 lots each.',
      'The new settings are saved (audit entry, before and after).',
      'The run starts again: ADC TF holds Long: it enters Long at once. New trades use 22 Dec (weekly).',
    ])
  })

  it('orders already out finish first', () => {
    const card = runCard({ operation: 'enter_long' })
    expect(modifySteps(card, plan())[1]).toBe('Orders already out finish first; then what it holds is squared off.')
  })

  it('a run holding nothing squares off nothing; with no worked-out plan it names the start setting', () => {
    const flat = runCard({ state: 'flat', state_words: 'Flat', positions: [] })
    expect(modifySteps(flat, undefined)).toEqual([
      'No new orders for this run from now.',
      'It holds nothing, so nothing is squared off.',
      'The new settings are saved (audit entry, before and after).',
      'The run starts again with the new settings and the start setting (rule A6).',
    ])
  })
})
