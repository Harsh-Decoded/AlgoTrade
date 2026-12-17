// Trades in the states of the approved previews (brief ALG-8b D1-D4, A3-A6; part 9b D1-D3, A1-A3;
// docs/design/screens/orders-and-trades): today's fills, each matched to its order with the quote it used; a settlement
// at expiry, a fill with no order; one decision picked; no fills yet; loading; could not read; the database lost; and the
// live run's executions beside the paper fills, an order filled in parts, a position taken by Check positions, Live
// picked before any run went live. Drawn from plain values with React's own server renderer. Sample values only.
import { renderToStaticMarkup } from 'react-dom/server'
import { describe, expect, it } from 'vitest'
import { NEWEST_FIRST } from '@/components/app/records'
import type { FillsSummary } from '@/lib/engine/types'
import { LIVE_RUN, RUN_NAMES, fillRow, liveFill, tradesPage } from '@/test/records'
import { TradesScreen, type TradesScreenProps } from './TradesPage'

const ENTITY: Record<string, string> = { lt: '<', gt: '>', amp: '&', quot: '"', '#x27': "'" }
const textOf = (html: string) =>
  html
    .replace(/<[^>]+>/g, ' ')
    .replace(/\s+/g, ' ')
    .replace(/&(lt|gt|amp|quot|#x27);/g, (_, name: string) => ENTITY[name]!)

const nothing = () => undefined
const TODAY = '2026-12-15'
const NO_FILLS: FillsSummary = { fills: 0, live: 0, matched: 0, orders: 0, settlements: 0, taken: 0, orders_without_fill: 0 }

function draw(over: Partial<TradesScreenProps> = {}) {
  const html = renderToStaticMarkup(
    <TradesScreen
      page={tradesPage()}
      error={null}
      accountName="CLIENT-04"
      days={[TODAY, '2026-12-14']}
      day={TODAY}
      today={TODAY}
      runId={null}
      decisionId={null}
      mode="all"
      sorting={NEWEST_FIRST}
      dbDown={false}
      dbSince={null}
      onDay={nothing}
      onRun={nothing}
      onDecision={nothing}
      onMode={nothing}
      onPage={nothing}
      onSort={nothing}
      onOpenRun={nothing}
      onChain={nothing}
      onRetry={nothing}
      onNewRun={nothing}
      {...over}
    />,
  )
  return { html, text: textOf(html) }
}

describe('Trades', () => {
  it('a fill: when, run and decision, contract, side, lots and units, price, the quote it used and the order it filled (rule D1)', () => {
    const { text } = draw()
    expect(text).toContain('Every fill on CLIENT-04: paper fills from the paper ledger, live executions from the broker’s trade book, each matched to its order. Times IST.')
    expect(text).toContain('09:15:04.119 NIFTY EMA Band #1 PAPER D-5092 · trade 3 NIFTY 15 Dec 24150 PE Bought 27 1,755 units 3.10 best ask 09:15:04.002 sent 09:15:04.118 child 1 of 2 1 ms')
    // paper alone: the summary as in 8b
    expect(text).toContain('1 fill, matched to its order 1 of 1 order filled 0 orders without a fill 0 fills without an order (settlements at expiry)')
    expect(text).toContain('Mode All Live Paper')
    expect(text).not.toContain('On paper an order fills once and whole')
  })

  it('a contract settled at expiry: a fill with no order, at its intrinsic value from spot (rule D2)', () => {
    const settled = fillRow({ fill_id: '0193f5a2-0000-7000-8000-00000000f009', filled_at: '2026-12-15T10:00:00Z', side: 'settled_bought', contract: 'NIFTY 15 Dec 24250 PE', price: '0.00', quote: 'expiry', quote_at: null, spot: '24288.95', order_id: null, sent_at: null, child: null, children: null, attempt: null, after_sending_ms: null, decision_id: 5601 })
    const { text } = draw({ page: tradesPage({ rows: [settled, fillRow()], total: 2, summary: { ...NO_FILLS, fills: 2, matched: 1, orders: 1, settlements: 1 } }) })
    expect(text).toContain('15:30:00.000 NIFTY EMA Band #1 PAPER D-5601 · trade 3 NIFTY 15 Dec 24250 PE Settled (bought back) 27 1,755 units 0.00 intrinsic value from spot 24,288.95 no order settlement at expiry —')
    expect(text).toContain('2 fills: 1 matched to their order, 1 settlement at expiry')
  })

  it('one decision picked shows only its fills and the way back (rule A6)', () => {
    const { text } = draw({ decisionId: 5092 })
    expect(text).toContain('Trades of D-5092')
    expect(text).toContain('Showing D-5092 only')
    expect(text).toContain('Show all fills')
    // beside it, the decision's whole chain on Logs and alerts (8c rule C4)
    expect(text).toContain('Whole chain')
  })

  it('no fills yet: says what fills the list (rule A4)', () => {
    const { text } = draw({ page: tradesPage({ rows: [], total: 0, summary: NO_FILLS }) })
    expect(text).toContain('No fills today yet')
    expect(text).toContain('Fills show here as orders fill: paper ones in the paper ledger, live ones as the broker reports its executions; the market opens at 09:15.')
  })

  it('an order without a fill is counted for a look', () => {
    const { text, html } = draw({ page: tradesPage({ summary: { ...NO_FILLS, fills: 1, matched: 1, orders: 1, orders_without_fill: 2 } }) })
    expect(text).toContain('1 of 3 orders filled 2 orders without a fill')
    expect(html).toContain('text-warning')
  })

  it('loading shows grey bars; a failed read says so; the database lost keeps the rows, dimmed', () => {
    expect(draw({ page: undefined }).html).toContain('aria-busy="true"')
    expect(draw({ page: undefined, error: { code: 'records.unreadable', message: 'The records could not be read.', trace_id: 'abc' } }).text).toContain('Could not read the trades')
    const down = draw({ dbDown: true, dbSince: '2026-12-15T05:54:20Z' })
    expect(down.text).toContain('The database is not reachable: not updating since 11:24:20')
    expect(down.html).toContain('opacity-60')
  })

  // ---- 9b: the live run's executions (the previews' Thu 17 Dec, NIFTY ADC TF #2 with 1 lot; Fri 18 Dec with 5 lots)

  const LIVE_DAY = '2026-12-17'
  const liveDay = (rows: ReturnType<typeof liveFill>[], summary: Partial<FillsSummary>, over: Partial<TradesScreenProps> = {}) =>
    draw({ day: LIVE_DAY, today: LIVE_DAY, days: [LIVE_DAY], page: tradesPage({ day: LIVE_DAY, runs: [...RUN_NAMES, LIVE_RUN], rows, total: rows.length, summary: { ...NO_FILLS, ...summary } }), ...over })

  it('9b D1, D3: each live execution with the broker’s trade number and the order it filled, beside the paper fills', () => {
    const put = liveFill({ fill_id: '0193f5a2-0000-7000-8000-00000000f102', filled_at: '2026-12-17T04:29:03.664Z', contract: 'NIFTY 22 Dec 24300 PE', side: 'sold', price: '170.10', order_id: '0193f5a2-0000-7000-8000-00000000e002', sent_at: '2026-12-17T04:29:02.701Z', after_sending_ms: 963, trade_number: '3308951', broker_order_id: '2190766871' })
    const hedge = fillRow({ filled_at: '2026-12-17T03:46:00.231Z', decision_id: 6075, trade: 4, contract: 'NIFTY 22 Dec 25050 CE', side: 'sold', lots: 19, units: 1235, price: '7.40', quote: 'bid', quote_at: '2026-12-17T03:46:00.118Z', sent_at: '2026-12-17T03:46:00.230Z', child: 2 })
    const { text } = liveDay([put, liveFill(), hedge], { fills: 3, live: 2, matched: 3, orders: 3 })
    expect(text).toContain('09:59:03.664 NIFTY ADC TF #2 LIVE D-6120 · trade 1 NIFTY 22 Dec 24300 PE Sold 1 65 units 170.10 Trade 3308951 the broker’s execution broker 2190766871 sent 09:59:02.701 · try 1 of 3 963 ms')
    expect(text).toContain('09:59:02.655 NIFTY ADC TF #2 LIVE D-6120 · trade 1 NIFTY 22 Dec 24300 CE Bought 1 65 units 182.45 Trade 3308927 the broker’s execution broker 2190766863 sent 09:59:01.648 · try 1 of 3 1.01 s')
    expect(text).toContain('09:16:00.231 NIFTY EMA Band #1 PAPER D-6075 · trade 4 NIFTY 22 Dec 25050 CE Sold 19 1,235 units 7.40 best bid 09:16:00.118 sent 09:16:00.230 child 2 of 2 1 ms')
    expect(text).toContain('3 fills: 2 live executions with the broker’s trade numbers, 1 paper each names its order 0 orders without a fill 0 fills without an order')
  })

  it('9b D1, D3: an order filled in parts has one row per execution, with its lots so far; each execution counted once', () => {
    const order = { decision_id: 6588, trade: 2, contract: 'NIFTY 22 Dec 24250 PE', order_id: '0193f5a2-0000-7000-8000-00000000e021', sent_at: '2026-12-18T04:42:01.639Z', broker_order_id: '2190812574', order_lots: 5 }
    const first = liveFill({ ...order, fill_id: '0193f5a2-0000-7000-8000-00000000f121', filled_at: '2026-12-18T04:42:02.081Z', lots: 2, units: 130, price: '151.10', after_sending_ms: 442, trade_number: '3402117', lots_so_far: 2, execution: 1 })
    const second = liveFill({ ...order, fill_id: '0193f5a2-0000-7000-8000-00000000f122', filled_at: '2026-12-18T04:42:02.744Z', lots: 1, units: 65, price: '151.10', after_sending_ms: 1105, trade_number: '3402119', lots_so_far: 3, execution: 2 })
    const again = liveFill({ ...order, fill_id: '0193f5a2-0000-7000-8000-00000000f123', order_id: '0193f5a2-0000-7000-8000-00000000e022', filled_at: '2026-12-18T04:42:13.218Z', sent_at: '2026-12-18T04:42:12.236Z', lots: 2, units: 130, price: '153.40', attempt: 2, after_sending_ms: 982, trade_number: '3402260', broker_order_id: '2190812611', order_lots: 2, lots_so_far: 2 })
    const call = liveFill({ fill_id: '0193f5a2-0000-7000-8000-00000000f124', decision_id: 6588, trade: 2, contract: 'NIFTY 22 Dec 24250 CE', side: 'sold', filled_at: '2026-12-18T04:42:14.196Z', sent_at: '2026-12-18T04:42:13.262Z', lots: 5, units: 325, price: '160.20', after_sending_ms: 934, trade_number: '3402291', broker_order_id: '2190812640', order_lots: 5, lots_so_far: 5 })
    const { text } = liveDay([call, again, second, first], { fills: 4, live: 4, matched: 4, orders: 3 })
    expect(text).toContain('NIFTY 22 Dec 24250 CE Sold 5 325 units 160.20 Trade 3402291 the broker’s execution broker 2190812640 sent 10:12:13.262 · try 1 of 3 934 ms')
    expect(text).toContain('NIFTY 22 Dec 24250 PE Bought 2 130 units 153.40 Trade 3402260 the broker’s execution broker 2190812611 sent 10:12:12.236 · try 2 of 3 982 ms')
    expect(text).toContain('10:12:02.744 NIFTY ADC TF #2 LIVE D-6588 · trade 2 NIFTY 22 Dec 24250 PE Bought 1 65 units 151.10 Trade 3402119 the broker’s execution broker 2190812574 sent 10:12:01.639 · try 1 of 3 · 3 of 5 lots now 1.11 s')
    expect(text).toContain('10:12:02.081 NIFTY ADC TF #2 LIVE D-6588 · trade 2 NIFTY 22 Dec 24250 PE Bought 2 130 units 151.10 Trade 3402117 the broker’s execution broker 2190812574 sent 10:12:01.639 · try 1 of 3 · 2 of 5 lots 442 ms')
    expect(text).toContain('4 executions for 3 orders, each counted once by its trade number each names its order 0 orders without an execution 0 fills without an order')
  })

  it('9b D2: a position taken by Check positions is a fill with no order and no trade number', () => {
    const taken = liveFill({ fill_id: '0193f5a2-0000-7000-8000-00000000f131', filled_at: '2026-12-17T05:56:10Z', decision_id: 6210, quote: 'taken', order_id: null, sent_at: null, child: null, children: null, attempt: null, after_sending_ms: null, trade_number: null, broker_order_id: null, tries_at_most: null, order_lots: null, lots_so_far: null, execution: null })
    const { text } = liveDay([taken, liveFill()], { fills: 2, live: 2, matched: 1, orders: 1, taken: 1, orders_without_fill: 1 })
    expect(text).toContain('11:26:10.000 NIFTY ADC TF #2 LIVE D-6210 · trade 1 NIFTY 22 Dec 24300 CE Bought 1 65 units 182.45 Taken from the broker by Check positions no order position taken —')
    expect(text).toContain('2 fills: 1 live execution with the broker’s trade numbers, 1 position taken from the broker it names its order 1 order without a fill 1 fill without an order (1 taken by Check positions)')
  })

  it('9b A2: Live picked before any run went live says how a run goes live', () => {
    const { text } = draw({ mode: 'live', page: tradesPage({ rows: [], total: 0, summary: NO_FILLS }) })
    expect(text).toContain('No live run on CLIENT-04 yet')
    expect(text).toContain('Paper fills show with All or Paper.')
    const quiet = liveDay([], {}, { mode: 'live' }).text
    expect(quiet).toContain('No live fills today yet')
  })
})
