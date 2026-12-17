// Orders in the states of the approved preview (brief ALG-8b C1-C5, A3-A6; docs/design/screens/orders-and-trades):
// today's orders with the opening that sent nothing; an order open, waiting for its price; not filled and sent again;
// one decision picked; no orders yet; loading; could not read; the database lost. Drawn from plain values with React's
// own server renderer. Sample values only.
import { renderToStaticMarkup } from 'react-dom/server'
import { describe, expect, it } from 'vitest'
import { NEWEST_FIRST } from '@/components/app/records'
import { RUN_NAMES, decisionView, ordersPage, paperOrder } from '@/test/records'
import { OrdersScreen, type OrdersScreenProps } from './OrdersPage'

const ENTITY: Record<string, string> = { lt: '<', gt: '>', amp: '&', quot: '"', '#x27': "'" }
const textOf = (html: string) =>
  html
    .replace(/<[^>]+>/g, ' ')
    .replace(/\s+/g, ' ')
    .replace(/&(lt|gt|amp|quot|#x27);/g, (_, name: string) => ENTITY[name]!)

const nothing = () => undefined
const TODAY = '2026-12-15'

function draw(over: Partial<OrdersScreenProps> = {}) {
  const html = renderToStaticMarkup(
    <OrdersScreen
      page={ordersPage()}
      error={null}
      accountName="CLIENT-04"
      days={[TODAY, '2026-12-14', '2026-12-11']}
      day={TODAY}
      today={TODAY}
      runId={null}
      status="all"
      sorting={NEWEST_FIRST}
      dbDown={false}
      dbSince={null}
      onDay={nothing}
      onRun={nothing}
      onStatus={nothing}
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

describe('Orders', () => {
  it('today: one row per child order, newest first, with the run, decision, trade, what it was for, status, price and latency', () => {
    const { text } = draw()
    expect(text).toContain('Every paper order sent for CLIENT-04, with its status, child number and latency (from the message or timer to sending). Times IST.')
    expect(text).toContain('PAPER')
    expect(text).toContain('Today · Tue 15 Dec')
    expect(text).toContain(
      '09:15:04.119 NIFTY EMA Band #1 D-5092 · trade 3 Reverse to Short: close the Long NIFTY 15 Dec 24150 PE Buy 19 1,235 units 2 of 2 Filled 09:15:04.121 3.10 best ask 4.11 s fresh prices at the open',
    )
    expect(text).toContain('09:15:04.118 NIFTY EMA Band #1 D-5092 · trade 3')
    expect(text.indexOf('09:15:04.119')).toBeLessThan(text.indexOf('09:15:04.118'))
    expect(text).toContain('2 orders 2 filled 0 open 0 not filled 0 cancelled 1 opening sent nothing 0 of 2 within the 500 ms target; slowest 4.11 s ( D-5092 : fresh prices at the open)')
    expect(text).toContain('All 2 Open 0 Filled 2 Not filled 0 Cancelled 0')
    expect(text).toContain('2 of 2')
  })

  it('G4 (brief ALG-9): says it shows paper only while live trading is on, with the way to the broker’s own view', () => {
    const { text } = draw({ paperOnly: true, onInteractive: () => undefined })
    expect(text).toContain('Paper runs only Live orders and fills come here with part 9b; the broker’s own view is on Interactive API. Interactive API')
    expect(draw().text).not.toContain('Paper runs only')
  })

  it('an opening that sent no order is listed with why (rule C4)', () => {
    const { text } = draw()
    expect(text).toContain('Openings that sent no order')
    expect(text).toContain('10:45:02.311 BANKNIFTY EMA Band #1 D-5196 · Enter Long Margin short ₹71,40,600.00 needed, ₹62,95,166.75 available: ₹8,45,433.25 missing the run paused')
  })

  it('an order open waits for its price: the fill check time, no price yet (rule C2)', () => {
    const open = paperOrder({ contract: 'NIFTY 22 Dec 24300 CE', side: 'sell', what_for: 'Reverse to Short: open the Short', trade: 4, status: 'open', filled_at: null, price: null, waited_ms: null, check_at: '2026-12-15T03:45:14.259Z', sent_at: '2026-12-15T03:45:04.259Z', latency_us: 4_250_000 })
    const { text } = draw({ page: ordersPage({ rows: [open], total: 1, summary: { ...ordersPage().summary, orders: 1, filled: 0, open: 1 } }) })
    expect(text).toContain('Sell 27 1,755 units 1 of 2 Open waiting for a bid · fill check 09:15:14 —')
    expect(text).toContain('Open 1')
  })

  it('not filled at its 10 s check, then sent again and filled after waiting for a bid (rule C8)', () => {
    const missed = paperOrder({ run_id: RUN_NAMES[2]!.run_id, run_label: 'BANKNIFTY EMA Band #1', decision_id: 4610, trade: 1, what_for: 'Enter Short', contract: 'BANKNIFTY 29 Dec 54400 CE', side: 'sell', lots: 30, units: 900, status: 'not_filled', filled_at: null, price: null, latency_us: 340_000, latency_why: null, sent_at: '2026-12-15T05:35:04.352Z' })
    const again = paperOrder({ ...missed, order_id: '0193f5a2-0000-7000-8000-00000000d009', attempt: 2, status: 'filled', filled_at: '2026-12-15T05:35:14.702Z', price: '712.35', waited_ms: 347, latency_us: 10_340_000, latency_why: 'sent again after its check', sent_at: '2026-12-15T05:35:14.355Z' })
    const { text, html } = draw({ page: ordersPage({ rows: [again, missed], total: 2, sent_nothing: [] }) })
    expect(text).toContain('11:05:14.355 BANKNIFTY EMA Band #1 D-4610 · trade 1 Enter Short BANKNIFTY 29 Dec 54400 CE Sell 30 900 units 1 of 2 2nd try Filled 11:05:14.702 · waited 0.35 s for a bid 712.35 best bid 10.34 s sent again after its check')
    expect(text).toContain('11:05:04.352 BANKNIFTY EMA Band #1 D-4610 · trade 1 Enter Short BANKNIFTY 29 Dec 54400 CE Sell 30 900 units 1 of 2 Not filled no bid · cancelled at its 10 s check — 340 ms')
    expect(html).toContain('text-destructive')
  })

  it('one decision picked: only its orders, its facts in the summary, and the way back to all orders (rule A6)', () => {
    const { text } = draw({ page: ordersPage({ decision: decisionView(), rows: [paperOrder()], total: 1 }) })
    expect(text).toContain('Orders of D-5092')
    expect(text).toContain('Showing D-5092 only: NIFTY EMA Band #1, reverse to Short on a message at 09:15:00')
    expect(text).toContain('waited 4.10 s for fresh prices and the margin check')
    expect(text).toContain('strike 24300, 22 Dec, CE 196.05 and PE 194.50, difference 1.55')
    expect(text).toContain('margin ₹42,05,210.00 needed; ₹39,98,120.50 available + ₹6,12,500.00 the closing legs free')
    expect(text).toContain('8 orders, all filled')
    expect(text).toContain('Show all orders')
    // beside it, the decision's whole chain on Logs and alerts (8c rule C4)
    expect(text).toContain('Whole chain')
    expect(text).not.toContain('Openings that sent no order')
  })

  it('no orders yet: says what fills the list and that earlier days are in the picker (rule A4)', () => {
    const { text } = draw({ page: ordersPage({ rows: [], total: 0, sent_nothing: [], summary: { orders: 0, filled: 0, open: 0, not_filled: 0, cancelled: 0, sent_nothing: 0, within_target: 0, slowest: null } }) })
    expect(text).toContain('No orders today yet')
    expect(text).toContain('Orders show here as runs send them; the market opens at 09:15. Earlier days are in the day picker.')
    expect(text).not.toContain('within the 500 ms target')
  })

  it('an earlier day with a filter and no rows says so', () => {
    const { text } = draw({ day: '2026-12-14', status: 'not_filled', page: ordersPage({ day: '2026-12-14', rows: [], total: 0, sent_nothing: [] }) })
    expect(text).toContain('No not filled orders on Mon 14 Dec 2026 for this filter')
  })

  it('loading shows grey bars, never zeros; a failed read says so with a retry', () => {
    const loading = draw({ page: undefined })
    expect(loading.html).toContain('aria-busy="true"')
    expect(loading.text).not.toContain('0 orders')
    const failed = draw({ page: undefined, error: { code: 'records.unreadable', message: 'The records could not be read.', trace_id: 'abc' } })
    expect(failed.text).toContain('Could not read the orders')
  })

  it('the database lost: the last rows stay, dimmed, with the time they stopped updating', () => {
    const { text, html } = draw({ dbDown: true, dbSince: '2026-12-15T05:54:20Z' })
    expect(text).toContain('The database is not reachable: not updating since 11:24:20')
    expect(text).toContain('No order is sent while it is down')
    expect(html).toContain('opacity-60')
    expect(text).toContain('09:15:04.118')
  })
})
