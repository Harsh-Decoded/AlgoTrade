// The Strategies page in the states of the approved preview (brief ALG-7 part 7a test plan): two strategies, a row
// late, not mapped, version differs, just added, no strategies, loading, the database down, retired and DEMO; also
// the form's own checks and the dialogs' pure parts. Drawn from plain values with React's own server renderer, so no
// browser is needed (the dialogs themselves are seen in the screenshots). Sample values only.
import { renderToStaticMarkup } from 'react-dom/server'
import { describe, expect, it } from 'vitest'
import { brand } from '@/lib/brand'
import type { StrategyView } from '@/lib/engine/types'
import { PRESETS, alertRowView, demoView, emaBandView, instrumentOption, instrumentOptions, lastMessage, strategiesView, strategyView, trendView } from '@/test/rows'
import type { StrategyActions } from './detail'
import { matchingInstruments, startingValues } from './dialogs'
import { StrategiesScreen, pickedStrategy, type StrategiesScreenProps } from './StrategiesPage'
import { runCard } from '@/test/runs'
import { alertsWords, checkValues } from './StrategyFormDialog'

const ENTITY: Record<string, string> = { lt: '<', gt: '>', amp: '&', quot: '"', '#x27': "'" }
const textOf = (html: string) =>
  html
    .replace(/<[^>]+>/g, ' ')
    .replace(/\s+/g, ' ')
    .replace(/&(lt|gt|amp|quot|#x27);/g, (_, name: string) => ENTITY[name]!)

const nothing = () => undefined
const actions: StrategyActions = {
  edit: nothing,
  newCode: nothing,
  retire: nothing,
  reuse: async () => undefined,
  addAlert: nothing,
  removeAlert: nothing,
  addScript: nothing,
  viewScript: nothing,
  copySecret: nothing,
  copy: nothing,
  openRun: nothing,
}

function draw(over: Partial<StrategiesScreenProps> = {}) {
  const html = renderToStaticMarkup(
    <StrategiesScreen view={strategiesView()} error={null} staleReason={null} today="2026-12-15" runs={[]} selected={null} onSelect={nothing} onAdd={nothing} onRetry={nothing} actions={actions} {...over} />,
  )
  return { html, text: textOf(html) }
}

/** EMA Band with BANKNIFTY quiet since its 10:55 candle's message at 11:05:02. */
function emaLate(): StrategyView {
  const ema = emaBandView()
  const bank = alertRowView({
    ...ema.rows[1]!,
    last: lastMessage({ side: 'flat', candle_time: '2026-12-15T05:25:00Z', received_at: '2026-12-15T05:35:02Z', decision_id: 377 }),
    accepted_today: 10,
    light: { state: 'quiet', last_today: '2026-12-15T05:35:02Z' },
  })
  return { ...ema, rows: [ema.rows[0]!, bank] }
}

describe('Strategies page', () => {
  it('lists on each alert row the runs its messages reach, not the stopped ones (ALG-7 PICK 16, brief ALG-8)', () => {
    const row = strategyView().rows[0]!
    const following = runCard({ run_id: 'r1', label: 'NIFTY ADC TF #1', alert_row_id: row.alert_row_id })
    const second = runCard({ run_id: 'r2', label: 'NIFTY ADC TF #2', alert_row_id: row.alert_row_id, status: 'paused' })
    const stopped = runCard({ run_id: 'r3', label: 'NIFTY ADC TF old', alert_row_id: row.alert_row_id, status: 'stopped' })
    const { text } = draw({ runs: [following, second, stopped] })
    expect(text).toContain('alert time of 1 min 30 s NIFTY ADC TF #1 NIFTY ADC TF #2')
    expect(text).not.toContain('NIFTY ADC TF old')
    // before the runs have loaded the cell stays empty rather than saying None
    expect(draw({ runs: undefined }).text).not.toContain('alert time of 1 min 30 s None')
  })

  it('two strategies: the list with lights, the picked one with its alert row, TradingView steps, settings, copies and history', () => {
    const { html, text } = draw()
    expect(text).toContain(
      `Strategies Each strategy runs as a script in TradingView and sends its side at every finished candle. ${brand.product} keeps a short record of each one, maps its alerts to instruments and checks every message. Add strategy`,
    )
    expect(text).toContain('Strategies 2 ADC TF 1 min On time : Every alert on time NIFTY · 11:24:01 EMA Band 10 min On time : Every alert on time NIFTY, BANKNIFTY · 11:15:03')
    expect(text).toContain('Retired TREND 15 15 min Retired Mon 14 Dec · NIFTY')
    expect(html).toContain('aria-current="true"')
    expect(text).toContain('ADC TF Active Rules run in TradingView 1-minute candles · added Mon 14 Dec 2026 16:31 IST Edit')
    expect(text).toContain('Alerts mapped to ADC TF One TradingView alert per instrument serves every run of ADC TF on it. Times IST; counts since midnight. Add alert')
    expect(text).toContain('NIFTY NSE · index NIFTY Long 11:23 candle, at 11:24:01 129 accepted · 2 not followed')
    expect(text).toContain('On time : Last accepted message at 11:24:01 IST, inside ADC TF’s alert time of 1 min 30 s None')
    expect(text).toContain('Open NIFTY’s own chart ( NSE:NIFTY ) with 1-minute candles. Add the ADC TF script and type its three settings: Strategy name ADC TF Copy Instrument name NIFTY Copy Secret code')
    expect(text).toContain('paste the alert address. No alert address yet. Until it is set up, only this PC can send messages, to 127.0.0.1:8442. Set it up on TradingView alerts .')
    expect(text).toContain('"candle_time": "2026-12-15T11:23:00+05:30", "script_version": "2026-12-14.1", "secret": "(the secret code)"')
    expect(text).toContain('Candles a day 375 , 09:15 to 15:29 the 15:29 candle ends at 15:30 Sides it sends Long, Short, Flat Missing-signal times alert after 1 min 30 s, square off after 5 min')
    expect(text).toContain('Secret code •••••••••••••••• Copy New code in this computer’s key store Script version in messages 2026-12-14.1 the newest copy')
    expect(text).toContain('Mon 14 Dec 16:35 2026-12-14.1 6 values: slow view candles 30 minutes, lead factor 1.27')
    expect(text).toContain('Mon 14 Dec 16:31:05 Strategy added from the ADC TF preset: 1-minute candles; Long, Short, Flat; 1 min 30 s and 5 min')
    // never a secret code, and nothing that trades (rule G1)
    expect(text).not.toMatch(/Place order|Square off now|Buy now|Sell now/)
  })

  it('step 3 with the alert address (part 7b): Copy for it, and while its certificate is missing, where to finish it', () => {
    const url = 'https://alerts.yourdomain.example/hooks/tradingview'
    const working = draw({ address: { url, working: true } }).text
    expect(working).toContain(`paste the alert address: ${url} Copy Each message names the script’s version`)
    expect(working).not.toContain('TradingView alerts .')
    const waiting = draw({ address: { url, working: false } }).text
    expect(waiting).toContain(`paste the alert address: ${url} Copy TradingView can send to it once its certificate is in place: see TradingView alerts .`)
  })

  it('d4 a row late: amber light with the time, the list says “1 late” and the hint names the candle with no message', () => {
    const late = emaLate()
    const { text } = draw({ view: strategiesView({ strategies: [strategyView(), late, trendView()] }), selected: late.strategy_id })
    expect(text).toContain('EMA Band 10 min 1 late : BANKNIFTY: no accepted message since 11:05:02 IST NIFTY, BANKNIFTY · 11:15:02')
    expect(text).toContain('BANKNIFTY NSE · index BANKNIFTY Flat 10:55 candle, at 11:05:02 10 accepted · 1 not followed : Ignored, late: the 10:35 candle at 10:56:20')
    expect(text).toContain('Late · none since 11:05:02 : No accepted message since 11:05:02 IST: longer than EMA Band’s alert time of 11 min')
    expect(text).toContain(
      'BANKNIFTY: no accepted message since 11:05:02 IST, and the 11:05 candle ended at 11:15. TradingView’s alert log shows whether that alert fired. The missing-signal watch of each run on it acts on this.',
    )
    expect(text).toContain('the 15:25 candle ends at 15:30, after 5 minutes')
  })

  it('c4 not mapped: the rejected instrument under the rows with Add alert and the hint', () => {
    const unmapped = strategyView({ not_mapped: [{ instrument: 'BANKNIFTY', count: 6, last_at: '2026-12-15T05:54:02Z' }] })
    const { text } = draw({ view: strategiesView({ strategies: [unmapped, emaBandView(), trendView()] }) })
    expect(text).toContain('ADC TF 1 min Not mapped : Messages for BANKNIFTY are rejected: no alert for it NIFTY · 11:24:01')
    expect(text).toContain('BANKNIFTY no alert BANKNIFTY Rejected: not mapped 6 rejected · last 11:24:02 Not followed : ADC TF has no alert for BANKNIFTY Add alert')
    expect(text).toContain('Messages for an instrument without an alert are rejected and not followed. Add the alert if ADC TF should follow BANKNIFTY; otherwise delete that alert in TradingView.')
  })

  it('e4 version differs: the row names the version, Settings says it is not the newest copy, and Script copies asks for one', () => {
    const version = strategyView({
      rows: [alertRowView({ last: lastMessage({ script_version: '2026-12-15.1', version_differs: true }) })],
      message_version: { version: '2026-12-15.1', since: '2026-12-15T04:32:01Z', matches_newest_copy: false },
    })
    const { text } = draw({ view: strategiesView({ strategies: [version, emaBandView(), trendView()] }) })
    expect(text).toContain('ADC TF 1 min Version differs : Its messages carry script version 2026-12-15.1; the newest copy is 2026-12-14.1')
    expect(text).toContain('Long 11:23 candle, at 11:24:01 version 2026-12-15.1')
    expect(text).toContain('Script version in messages 2026-12-15.1 not the newest copy, 2026-12-14.1')
    expect(text).toContain('Messages since 10:02:01 carry version 2026-12-15.1, which has no copy here. Add a copy of the new script; trading goes on.')
  })

  it('just added after the close: market closed, the next steps with the first message tomorrow, no copy yet', () => {
    const added = strategyView({
      rows: [alertRowView({ last: null, accepted_today: 0, not_followed_today: 0, not_followed: [], light: { state: 'market_closed' } })],
      copies: [],
      message_version: null,
    })
    const view = strategiesView({ as_of: '2026-12-14T11:03:20Z', market_open: false, next_open: '2026-12-15T03:45:00Z', strategies: [added] })
    const { text } = draw({ view, today: '2026-12-14' })
    expect(text).toContain('Strategies 1 ADC TF 1 min Market closed : Messages start with the 09:15 candle on Tue 15 Dec, at 09:16 IST NIFTY · no message yet')
    expect(text).toContain('NIFTY NSE · index NIFTY No message yet None Market closed')
    expect(text).toContain('Next, in TradingView. Messages start with the 09:15 candle tomorrow, Tue 15 Dec, at 09:16 IST.')
    expect(text).toContain('Script copies (record only) Dated copies of the ADC TF script and the values it runs with. No copy yet')
    expect(text).not.toContain('Script version in messages')
  })

  it('no strategies: the empty card with Add strategy, and no Add strategy in the page header', () => {
    const { text } = draw({ view: strategiesView({ strategies: [] }) })
    expect(text).toContain(
      `No strategies yet Each strategy runs as a script in TradingView. Add it here with its candle length and the sides it sends; ${brand.product} makes its secret code. Then make one TradingView alert per instrument. Add strategy`,
    )
    expect(text.match(/Add strategy/g)).toHaveLength(1)
  })

  it('loading shows skeletons; a first read that fails shows why with Retry', () => {
    expect(draw({ view: undefined }).html).toContain('aria-busy="true"')
    expect(draw({ view: undefined, error: new Error('engine stopped') }).text).toContain('Could not read the strategies engine stopped Retry')
  })

  it('the database down: the last view dimmed and not updating, every light grey, no changes offered', () => {
    const { html, text } = draw({ view: strategiesView({ as_of: '2026-12-15T05:50:14Z' }), staleReason: 'the database is not reachable.' })
    expect(text).toContain('Not updating since 11:20:14 IST: the database is not reachable. Try again')
    expect(text).toContain('ADC TF 1 min Not updating : As of 11:20:14 IST NIFTY · 11:24:01')
    expect(text).toContain('Not updating : As of 11:20:14 IST: the database is not reachable None')
    expect(html).toContain('opacity-60')
    expect(html).toMatch(/<button[^>]*disabled=""[^>]*>.*?Add strategy/)
    expect(text).not.toMatch(/Add alert|Add script copy|New code| Edit /)
  })

  it('a10 retired: the banner, Use again, no steps, the code kept for Use again, rejected messages', () => {
    const { text } = draw({ selected: trendView().strategy_id })
    expect(text).toContain('TREND 15 Retired Rules run in TradingView 15-minute candles · retired Mon 14 Dec 2026 16:58 IST Use again')
    expect(text).toContain('Retired. Its messages are rejected, like an unknown strategy’s. Its alerts, script copies and records stay. Use again brings it back with the same name and secret code.')
    expect(text).toContain('NIFTY NSE · index NIFTY No message yet None Retired : A retired strategy’s messages are rejected None')
    expect(text).toContain('Sides it sends Long, Flat a Short message is rejected')
    expect(text).toContain('Secret code Kept in this computer’s key store for Use again')
    expect(text).not.toContain('In TradingView Once per instrument')
    expect(text).not.toMatch(/Add alert|Add script copy|New code/)
  })

  it('DEMO in a development build: marked, read-only, its messages from this PC', () => {
    const { text } = draw({ view: strategiesView({ strategies: [demoView(), strategyView(), emaBandView(), trendView()] }) })
    expect(text).toContain('Strategies 3 DEMO Development 1 min On time : From just send-alert on this PC NIFTY · 11:24:00')
    expect(text).toContain('DEMO Development only 1-minute candles · from the development settings · read-only')
    expect(text).toContain('Development builds only. Start-up makes DEMO from the development settings, so that just send-alert goes through the same checks as TradingView.')
    expect(text).toContain('Short 11:23 candle, at 11:24:00 from this PC 7 accepted · 2 not followed : Rejected, wrong secret code: the 11:09 candle at 11:10:00')
    expect(text).toContain('Secret code From the development settings (APP_DEMO_SECRET) Where the rules run Nowhere: messages come from just send-alert on this PC')
    expect(text).toContain('Tue 15 Dec 08:40:12 Made at start-up from the development settings (APP_DEMO_SECRET)')
    expect(text).toContain('DEMO has no script: its messages come from just send-alert.')
    expect(text.split('DEMO Development only')[1]).not.toMatch(/ Edit |Retire|Add alert|Add script copy|New code/)
  })

  it('a10 a code missing from the key store says so and offers a new one', () => {
    const missing = strategyView({ secret: { state: 'missing' } })
    const { text } = draw({ view: strategiesView({ strategies: [missing] }) })
    expect(text).toContain('Secret code Not in this computer’s key store: its messages are rejected New code')
  })

  it('keeps the picked strategy while it exists, else the first', () => {
    const view = strategiesView()
    expect(pickedStrategy(view, emaBandView().strategy_id)?.name).toBe('EMA Band')
    expect(pickedStrategy(view, 'gone')?.name).toBe('ADC TF')
    expect(pickedStrategy(view, null)?.name).toBe('ADC TF')
    expect(pickedStrategy(strategiesView({ strategies: [] }), null)).toBeNull()
    expect(pickedStrategy(undefined, null)).toBeNull()
  })
})

describe('Add strategy and Edit: the form’s own checks (rules A6 to A9)', () => {
  const adc = { preset: 'adc_tf' as const, name: 'ADC TF', candle: 1, sides: ['long', 'short', 'flat'] as ('long' | 'short' | 'flat')[], alertAfter: '1 min 30 s', squareOffAfter: '5 min' }

  it('a preset’s values pass and become the settings the engine gets', () => {
    expect(checkValues(adc, false)).toEqual({
      errors: {},
      settings: { candle_minutes: 1, sends_long: true, sends_short: true, sends_flat: true, alert_after_secs: 90, square_off_after_secs: 300 },
    })
  })

  it('a6 the name: given, at most 32 characters, letters, digits, spaces, - and _; not checked in Edit', () => {
    expect(checkValues({ ...adc, name: ' ' }, false).errors.name).toBe('Give the strategy a name, such as ADC TF.')
    expect(checkValues({ ...adc, name: 'X'.repeat(33) }, false).errors.name).toBe('The name can have at most 32 characters.')
    expect(checkValues({ ...adc, name: 'ADC/TF' }, false).errors.name).toBe('The name can hold only letters, digits, spaces, - and _.')
    expect(checkValues({ ...adc, name: 'ADC/TF' }, true).errors.name).toBeUndefined()
  })

  it('a7 a8 a candle length and at least one side', () => {
    expect(checkValues({ ...adc, candle: 0 }, false).errors.candle).toBe('Pick the candle length of the chart the alerts run on.')
    expect(checkValues({ ...adc, sides: [] }, false).errors.sides).toBe('Pick at least one side the strategy sends.')
  })

  it('a9 the times: readable, at most 120 minutes, the alert longer than a candle, the square-off longer than the alert', () => {
    expect(checkValues({ ...adc, alertAfter: '90' }, false).errors.times).toBe('Write each time as 1 min 30 s, 5 min or 45 s.')
    expect(checkValues({ ...adc, squareOffAfter: '121 min' }, false).errors.times).toBe('Both times can be at most 120 minutes.')
    expect(checkValues({ ...adc, candle: 10, alertAfter: '10 min' }, false).errors.times).toBe('The alert time must be longer than one candle.')
    expect(checkValues({ ...adc, squareOffAfter: '1 min 30 s' }, false).errors.times).toBe('The square-off time must be longer than the alert time.')
    expect(checkValues({ ...adc, alertAfter: '1 min 30 s' }, false).settings).not.toBeNull()
  })

  it('names the alerts that must be made again after a new code or candle length', () => {
    expect(alertsWords(strategyView())).toBe('1 alert: NIFTY')
    expect(alertsWords(emaBandView())).toBe('2 alerts: NIFTY and BANKNIFTY')
    expect(alertsWords(strategyView({ rows: [] }))).toBeNull()
  })
})

describe('Add alert and Add script copy', () => {
  it('d2 finds instruments by name, the exact match first, then picked ones, then by name', () => {
    const options = instrumentOptions().instruments
    expect(matchingInstruments(options, 'nifty').map((o) => o.name)).toEqual(['NIFTY', 'BANKNIFTY', 'FINNIFTY'])
    expect(matchingInstruments(options, '').map((o) => o.name)).toEqual(['BANKNIFTY', 'NIFTY', 'SENSEX', 'FINNIFTY', 'RELIANCE'])
    expect(matchingInstruments(options, 'TCS')).toEqual([])
    const many = Array.from({ length: 60 }, (_, i) => instrumentOption({ name: `STOCK${String(i).padStart(2, '0')}`, kind: 'stock', picked: false }))
    expect(matchingInstruments(many, 'STOCK')).toHaveLength(50)
  })

  it('e2 a new copy starts from the last copy’s values, else the plan’s preset values, else one empty row', () => {
    expect(startingValues(strategyView(), PRESETS)).toMatchObject({ from: 'the last copy (2026-12-14.1)' })
    expect(startingValues(strategyView(), PRESETS).rows).toHaveLength(6)
    expect(startingValues(emaBandView({ copies: [] }), PRESETS)).toMatchObject({ from: 'the plan’s EMA Band values' })
    expect(startingValues(trendView(), PRESETS)).toEqual({ rows: [{ name: '', value: '' }], from: null })
  })
})
