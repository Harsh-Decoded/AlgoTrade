// Trades in the states of the approved preview (brief ALG-8b D1-D4, A3-A6; docs/design/screens/orders-and-trades):
// today's fills, each matched to its order with the quote it used; a settlement at expiry, a fill with no order; one
// decision picked; no fills yet; loading; could not read; the database lost. Drawn from plain values with React's own
// server renderer. Sample values only.
import { renderToStaticMarkup } from 'react-dom/server'
import { describe, expect, it } from 'vitest'
import { NEWEST_FIRST } from '@/components/app/records'
import { fillRow, tradesPage } from '@/test/records'
import { TradesScreen, type TradesScreenProps } from './TradesPage'

const ENTITY: Record<string, string> = { lt: '<', gt: '>', amp: '&', quot: '"', '#x27': "'" }
const textOf = (html: string) =>
  html
    .replace(/<[^>]+>/g, ' ')
    .replace(/\s+/g, ' ')
    .replace(/&(lt|gt|amp|quot|#x27);/g, (_, name: string) => ENTITY[name]!)

const nothing = () => undefined
const TODAY = '2026-12-15'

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
      sorting={NEWEST_FIRST}
      dbDown={false}
      dbSince={null}
      onDay={nothing}
      onRun={nothing}
      onDecision={nothing}
      onPage={nothing}
      onSort={nothing}
      onOpenRun={nothing}
      onChain={nothing}
      onRetry={nothing}
      {...over}
    />,
  )
  return { html, text: textOf(html) }
}

describe('Trades', () => {
  it('a fill: when, run and decision, contract, side, lots and units, price, the quote it used and the order it filled (rule D1)', () => {
    const { text } = draw()
    expect(text).toContain('Every fill on CLIENT-04’s paper ledger, matched to its order. Times IST.')
    expect(text).toContain('09:15:04.119 NIFTY EMA Band #1 D-5092 · trade 3 NIFTY 15 Dec 24150 PE Bought 27 1,755 units 3.10 best ask 09:15:04.002 sent 09:15:04.118 child 1 of 2 1 ms')
    expect(text).toContain('1 fill, matched to its order 1 of 1 order filled 0 orders without a fill 0 fills without an order (settlements at expiry)')
    expect(text).toContain('On paper an order fills once and whole')
  })

  it('a contract settled at expiry: a fill with no order, at its intrinsic value from spot (rule D2)', () => {
    const settled = fillRow({ fill_id: '0193f5a2-0000-7000-8000-00000000f009', filled_at: '2026-12-15T10:00:00Z', side: 'settled_bought', contract: 'NIFTY 15 Dec 24250 PE', price: '0.00', quote: 'expiry', quote_at: null, spot: '24288.95', order_id: null, sent_at: null, child: null, children: null, attempt: null, after_sending_ms: null, decision_id: 5601 })
    const { text } = draw({ page: tradesPage({ rows: [settled, fillRow()], total: 2, summary: { fills: 2, matched: 1, settlements: 1, orders_without_fill: 0 } }) })
    expect(text).toContain('15:30:00.000 NIFTY EMA Band #1 D-5601 · trade 3 NIFTY 15 Dec 24250 PE Settled (bought back) 27 1,755 units 0.00 intrinsic value from spot 24,288.95 no order settlement at expiry —')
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
    const { text } = draw({ page: tradesPage({ rows: [], total: 0, summary: { fills: 0, matched: 0, settlements: 0, orders_without_fill: 0 } }) })
    expect(text).toContain('No fills today yet')
    expect(text).toContain('Fills show here as paper orders fill; the market opens at 09:15.')
  })

  it('an order without a fill is counted for a look', () => {
    const { text, html } = draw({ page: tradesPage({ summary: { fills: 1, matched: 1, settlements: 0, orders_without_fill: 2 } }) })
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
})
