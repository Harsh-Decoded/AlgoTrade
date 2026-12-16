// Trade history in the states of the approved preview (brief ALG-8b E1-E8, A4; docs/design/screens/trade-history):
// the finished trades with the results per run and the total line; one run picked; a trade opened; the roll log and its
// other outcomes; no finished trade yet; loading; could not read; the database lost. Drawn from plain values with
// React's own server renderer. Sample values only.
import { renderToStaticMarkup } from 'react-dom/server'
import { describe, expect, it } from 'vitest'
import { NEWEST_FIRST } from '@/components/app/records'
import { ADC_ID, EMA_ID, RESULTS, rollLog, rollRow, runResult, tradeDetail, tradeHistory, tradeRow } from '@/test/records'
import type { Range } from './parts'
import { TradeHistoryScreen, type TradeHistoryScreenProps } from './TradeHistoryPage'

const ENTITY: Record<string, string> = { lt: '<', gt: '>', amp: '&', quot: '"', '#x27': "'" }
const textOf = (html: string) =>
  html
    .replace(/<[^>]+>/g, ' ')
    .replace(/\s+/g, ' ')
    .replace(/&(lt|gt|amp|quot|#x27);/g, (_, name: string) => ENTITY[name]!)

const nothing = () => undefined
const TODAY = '2026-12-15'

const range = (over: Partial<Range> = {}): Range => ({
  from: '2026-12-07',
  to: TODAY,
  days: [TODAY, '2026-12-14', '2026-12-11', '2026-12-10', '2026-12-09', '2026-12-08', '2026-12-07'],
  today: TODAY,
  isPeriod: true,
  onFrom: nothing,
  onTo: nothing,
  onPeriod: nothing,
  ...over,
})

function draw(over: Partial<TradeHistoryScreenProps> = {}) {
  const html = renderToStaticMarkup(
    <TradeHistoryScreen
      history={tradeHistory()}
      error={null}
      rolls={rollLog()}
      rollsError={null}
      accountName="CLIENT-04"
      tab="trades"
      runId={null}
      side="both"
      result="both"
      range={range()}
      sorting={NEWEST_FIRST}
      rollSorting={NEWEST_FIRST}
      picked={null}
      detail={{ error: null }}
      marketClosed
      dbDown={false}
      dbSince={null}
      onTab={nothing}
      onRun={nothing}
      onSide={nothing}
      onResult={nothing}
      onSort={nothing}
      onRollSort={nothing}
      onPage={nothing}
      onRollPage={nothing}
      onPick={nothing}
      onOpenRun={nothing}
      onDecision={nothing}
      onRetry={nothing}
      onRetryRolls={nothing}
      onRetryDetail={nothing}
      onRunning={nothing}
      {...over}
    />,
  )
  return { html, text: textOf(html) }
}

describe('Trade history', () => {
  it('a results card per run: finished, won and lost, their P&L, and the open trade at the close (rule E5)', () => {
    const { text } = draw()
    expect(text).toContain('Finished trades of the paper runs on CLIENT-04, and the roll log. P&L before charges. Times IST.')
    expect(text).toContain('This paper period, from Mon 7 Dec. The open trade is worked out as on Running strategies.')
    expect(text).toContain('NIFTY ADC TF #1 3 finished · 2 won · 1 lost −₹41,291.25 Open trade 4, Long: +₹1,18,618.50 at the close')
    expect(text).toContain('NIFTY EMA Band #1 3 finished · 1 won · 2 lost +₹38,421.50 Open trade 4, Short: −₹25,415.00 at the close')
    expect(text).toContain('BANKNIFTY EMA Band #1 1 finished · 0 won · 1 lost −₹8,475.00 Holds nothing · paused, margin short')
    expect(text).toContain('SENSEX ADC TF #1 1 finished · 0 won · 1 lost −₹1,01,325.00 Stopped Thu 10 Dec · max loss')
  })

  it('in market hours the open trade’s P&L is now', () => {
    expect(draw({ marketClosed: false }).text).toContain('Open trade 4, Long: +₹1,18,618.50 now')
  })

  it('each finished trade: run and trade, side, entry and exit with spot, why it ended with its decision, lasted, rolls, hedges, points and P&L (rule E4)', () => {
    const { text } = draw()
    expect(text).toContain('Finished trades 2 Roll log 1')
    expect(text).toContain(
      'NIFTY EMA Band #1 trade 3 Long Thu 10 Dec 14:05:12 spot 24,150.20 Tue 15 Dec 09:15:04 spot 24,276.85 Reversed to Short D-5092 4 trading days no roll 3 −₹26,312.00 +126.65 +₹3,02,588.00',
    )
    expect(text).toContain('SENSEX ADC TF #1 trade 1 Short Wed 9 Dec 09:32:02 spot 79,686.35 Thu 10 Dec 14:22:06 spot 79,899.80 Max loss D-2861 · the run stopped 2 trading days no roll 1 −₹3,125.00 −213.45 −₹1,01,325.00')
    expect(text).toContain('2 trades 1 won 1 lost P&L +₹2,01,263.00 average +₹1,00,631.50 best +₹3,02,588.00 worst −₹1,01,325.00')
  })

  it('the total line ties every booked rupee to the paper ledger (rule E2)', () => {
    const { text, html } = draw()
    expect(text).toContain('Finished trades +₹2,01,263.00 + booked inside the open trades +₹2,42,742.50 (hedges and rolls so far) = the paper ledger’s booked P&L since Mon 7 Dec +₹4,44,005.50')
    expect(html).toContain('title="Matches the paper ledger"')
  })

  it('a total that does not add up shows the sum and what the ledger says, never a quiet match', () => {
    const tie = { ...tradeHistory().tie!, ledger: '444000.00' }
    const { text, html } = draw({ history: tradeHistory({ tie }) })
    expect(text).toContain('+₹4,44,005.50 the paper ledger says +₹4,44,000.00')
    expect(html).not.toContain('title="Matches the paper ledger"')
  })

  it('one run picked: its card is marked and the total line is the run’s own (rule E5)', () => {
    const one = tradeHistory({
      rows: [tradeRow({ run_id: ADC_ID, run_label: 'NIFTY ADC TF #1', number: 1, pnl: '87587.50' })],
      total: 1,
      summary: { trades: 1, won: 1, lost: 0, pnl: '87587.50', average: '87587.50', best: '87587.50', worst: '87587.50' },
      tie: { finished: '87587.50', inside_open: '242742.50', outside: '0', ledger: '330330.00', since: '2026-12-07T04:11:00Z' },
    })
    const { text, html } = draw({ runId: ADC_ID, history: one })
    expect(html).toContain('aria-pressed="true"')
    expect(text).toContain('Finished trades +₹87,587.50 + booked inside its open trade +₹2,42,742.50 (hedges and rolls so far) = the run’s booked P&L since Mon 7 Dec +₹3,30,330.00')
  })

  it('a side or result filter hides the total line, which is about every trade', () => {
    const { text } = draw({ side: 'long' })
    expect(text).not.toContain('booked P&L since')
  })

  it('lines Check positions squared off outside any trade are rows of their own and count in the total (rule E3)', () => {
    const history = tradeHistory({
      outside: [{ run_id: EMA_ID, run_label: 'NIFTY EMA Band #1', at: '2026-12-14T05:00:00Z', decision_id: 4720, kind: 'leftovers', pnl: '-1250.00' }],
      tie: { finished: '201263.00', inside_open: '242742.50', outside: '-1250.00', ledger: '442755.50', since: '2026-12-07T04:11:00Z' },
    })
    const { text } = draw({ history })
    expect(text).toContain('NIFTY EMA Band #1 no trade — — Mon 14 Dec 10:30:00 Squared off by Check positions D-4720 — — — −₹1,250.00')
    expect(text).toContain('+ squared off outside any trade −₹1,250.00 = the paper ledger’s booked P&L since Mon 7 Dec +₹4,42,755.50')
  })

  it('a trade opened: what made its P&L in time order, each line with its decisions (rule E6)', () => {
    const { text, html } = draw({ picked: { runId: EMA_ID, number: 3 }, detail: { data: tradeDetail(), error: null } })
    expect(html).toContain('aria-expanded="true"')
    expect(text).toContain('What made NIFTY EMA Band #1’s trade 3 in time order; each line names its decision')
    expect(text).toContain(
      'Entry Thu 10 Dec 14:05:12 Reversed from Short: CE 24150 15 Dec bought at 141.20 (best ask), PE sold at 124.65 (best bid), 46 lots as 27 and 19 D-2803 · spot 24,150.20 · margin ₹41,05,330.00 needed —',
    )
    expect(text).toContain('Hedge 1 Mon 15:15 → Tue 09:16 PE 23500 22 Dec: bought at 21.30, sold at 17.55 D-4988 · D-5099 · sold after the trade ended; it protected this trade −₹11,212.50')
    expect(text).toContain(
      'Exit Tue 15 Dec 09:15:04 Reversed to Short: PE 24150 15 Dec bought back at 3.10 (best ask), CE sold at 129.65 (best bid) D-5092 · spot 24,276.85 · PE +₹3,63,434.50, CE −₹34,534.50 +₹3,28,900.00',
    )
    expect(text).toContain('Trade 3 4 trading days legs +₹3,28,900.00 · hedges −₹11,212.50 · no roll · points +126.65 (spot 24,150.20 to 24,276.85) +₹3,17,687.50')
  })

  it('a trade opened while its steps load, and when they cannot be read', () => {
    const loading = draw({ picked: { runId: EMA_ID, number: 3 }, detail: { error: null } })
    expect(loading.text).toContain('What made NIFTY EMA Band #1’s trade 3')
    expect(loading.html).toContain('aria-busy="true"')
    const failed = draw({ picked: { runId: EMA_ID, number: 3 }, detail: { error: { code: 'records.unreadable', message: 'The records could not be read.', trace_id: 'abc' } } })
    expect(failed.text).toContain('Could not read the trade’s steps')
  })

  it('the roll log: when and what made it, run and trade, the expiring legs and what they booked, the new legs, lots, spot and outcome (rule E7)', () => {
    const { text } = draw({ tab: 'rolls' })
    expect(text).toContain(
      'Tue 15 Dec 13:30:00 D-5459 · timer NIFTY ADC TF #1 trade 4 · Long 15 Dec 24250 CE sold 60.85, PE bought back 1.10 booked +₹2,72,772.50 22 Dec 24350 CE bought 186.80, PE sold 201.95 chosen again: CE 186.75, PE 202.00, difference 15.25 77 5,005 units 24,306.40 Rolled both new legs held',
    )
    expect(text).toContain('1 roll time action this paper period 1 rolled 0 not rolled 0 squared off because rolls were stopped')
    expect(text).toContain('A message before the roll time that reverses or exits is not a roll and is not listed.')
  })

  it('the roll log’s other outcomes: no fresh prices, then rolled at the next message; margin short; rolls stopped (rule E7)', () => {
    const noPrices = rollRow({ at: '2026-12-15T08:00:10Z', from: { ...rollRow().from!, call_price: null, put_price: null, booked: null }, to: null, lots: null, units: null, outcome: 'not_rolled_no_prices' })
    const next = rollRow({ decision_id: 5463, at: '2026-12-15T08:01:02Z', trigger: 'message', outcome: 'rolled_at_next_message' })
    const short = rollRow({ decision_id: 5470, from: { ...rollRow().from!, call_price: null, put_price: null, booked: null }, to: { ...rollRow().to!, call_price: null, put_price: null }, outcome: 'not_rolled_margin_short', missing: '412350.00' })
    const stopped = rollRow({ decision_id: 5480, to: null, outcome: 'squared_off_rolls_stopped' })
    const { text } = draw({ tab: 'rolls', rolls: rollLog({ rows: [stopped, short, next, noPrices], total: 4 }) })
    expect(text).toContain('15 Dec 24250 kept: no order sent — no strike had fresh prices within 10 s — 24,306.40 Not rolled: no fresh prices alert sent; tried again at the run’s next message')
    expect(text).toContain('D-5463 · message')
    expect(text).toContain('Rolled at the next message a row of its own')
    expect(text).toContain('22 Dec 24350 margin short by ₹4,12,350.00')
    expect(text).toContain('Not rolled: margin short the run paused; the legs settle at 15:30 if nothing closes them')
    expect(text).toContain('— rolls stopped with Stop new orders')
    expect(text).toContain('Squared off: rolls were stopped trade 4 ends here and moves to Finished trades')
    expect(text).toContain('4 roll time actions this paper period 1 rolled 2 not rolled 1 squared off because rolls were stopped')
  })

  it('no finished trade yet: no results card, and the empty state says what fills it and where the open trade is (rule A4)', () => {
    const results = [runResult({ finished: 0, won: 0, lost: 0, pnl: '0', open_trade: 1, open_pnl: '12500.00' })]
    const empty = tradeHistory({ results, rows: [], total: 0, summary: { trades: 0, won: 0, lost: 0, pnl: '0', average: null, best: null, worst: null }, tie: null })
    const { text } = draw({ history: empty, rolls: rollLog({ rows: [], total: 0 }) })
    expect(text).not.toContain('Results per run')
    expect(text).toContain('Finished trades 0 Roll log 0')
    expect(text).toContain('No finished trade yet')
    expect(text).toContain('A trade shows here once its legs are squared off. NIFTY ADC TF #1’s trade 1 is open: its P&L is on Running strategies.')
    expect(text).toContain('Running strategies')
  })

  it('a filter with no trade says so; dates other than the paper period offer the way back', () => {
    const empty = tradeHistory({ rows: [], total: 0, summary: { trades: 0, won: 0, lost: 0, pnl: '0', average: null, best: null, worst: null }, tie: null })
    expect(draw({ history: empty, result: 'profit' }).text).toContain('No finished trade matches these filters')
    const narrowed = draw({ range: range({ from: '2026-12-14', isPeriod: false }) })
    expect(narrowed.text).toContain('From Mon 14 Dec to Tue 15 Dec.')
    expect(narrowed.text).toContain('This paper period')
    expect(draw().text).toContain('this paper period')
  })

  it('loading shows grey bars; a failed read says so; the database lost keeps the rows, dimmed', () => {
    const loading = draw({ history: undefined, range: null })
    expect(loading.html).toContain('aria-busy="true"')
    expect(loading.text).not.toContain('0 trades')
    expect(draw({ history: undefined, range: null, error: { code: 'records.unreadable', message: 'The records could not be read.', trace_id: 'abc' } }).text).toContain('Could not read the trade history')
    const down = draw({ dbDown: true, dbSince: '2026-12-15T10:11:52Z' })
    expect(down.text).toContain('The database is not reachable: not updating since 15:41:52')
    expect(down.html).toContain('opacity-60')
    expect(down.text).toContain('NIFTY EMA Band #1 trade 3')
  })

  it('every run of the account is a card, the stopped one too', () => {
    const { text } = draw()
    for (const result of RESULTS) expect(text).toContain(result.run_label)
  })
})
