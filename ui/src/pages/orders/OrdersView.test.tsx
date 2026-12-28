// Orders in the states of the approved previews (brief ALG-8b C1-C5, A3-A6; part 9b C1-C5, A1-A3;
// docs/design/screens/orders-and-trades): today's orders with the opening that sent nothing; an order open, waiting for
// its price; not filled and sent again; one decision picked; no orders yet; loading; could not read; the database lost;
// and the live run's orders: today with All, tries then market, rejected by the broker, part-filled, the broker's other
// states, Live picked before any run went live. Drawn from plain values with React's own server renderer. Sample values
// only.
import { renderToStaticMarkup } from 'react-dom/server'
import { describe, expect, it } from 'vitest'
import { NEWEST_FIRST } from '@/components/app/records'
import type { OrdersSummary } from '@/lib/engine/types'
import { LIVE_RUN, RUN_NAMES, decisionView, liveOrder, livePutOrder, notSent, ordersPage, paperOrder } from '@/test/records'
import { OrdersScreen, type OrdersScreenProps } from './OrdersPage'

const ENTITY: Record<string, string> = { lt: '<', gt: '>', amp: '&', quot: '"', '#x27': "'" }
const textOf = (html: string) =>
  html
    .replace(/<[^>]+>/g, ' ')
    .replace(/\s+/g, ' ')
    .replace(/&(lt|gt|amp|quot|#x27);/g, (_, name: string) => ENTITY[name]!)

const nothing = () => undefined
const TODAY = '2026-12-15'
const NO_ORDERS: OrdersSummary = { orders: 0, live: 0, filled: 0, open: 0, part_filled: 0, not_filled: 0, cancelled: 0, rejected: 0, not_found: 0, sent_nothing: 0, within_target: 0, slowest: null }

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
      mode="all"
      sorting={NEWEST_FIRST}
      dbDown={false}
      dbSince={null}
      onDay={nothing}
      onRun={nothing}
      onStatus={nothing}
      onMode={nothing}
      onDecision={nothing}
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

describe('Orders', () => {
  it('today: one row per child order, newest first, with the run and its mode, decision, trade, what it was for, the order, status, price and latency', () => {
    const { text } = draw()
    expect(text).toContain('Every order sent for CLIENT-04, paper and live, with its status, child, try and latency (from the message or timer to sending). Times IST.')
    expect(text).toContain('Today · Tue 15 Dec')
    // 9b C1: a paper order fills at the best ask or bid of the paper ledger (decision 0031)
    expect(text).toContain(
      '09:15:04.119 NIFTY EMA Band #1 PAPER D-5092 · trade 3 Reverse to Short: close the Long NIFTY 15 Dec 24150 PE Buy 19 1,235 units 2 of 2 At the best ask paper ledger Filled 09:15:04.121 3.10 4.11 s fresh prices at the open',
    )
    expect(text).toContain('09:15:04.118 NIFTY EMA Band #1 PAPER D-5092 · trade 3')
    expect(text.indexOf('09:15:04.119')).toBeLessThan(text.indexOf('09:15:04.118'))
    expect(text).toContain('2 orders, all paper 2 filled 0 part-filled 0 open 0 not filled 0 cancelled 0 rejected 0 not found 1 opening sent nothing 0 of 2 within the 500 ms target; slowest 4.11 s ( D-5092 ’s put: fresh prices at the open)')
    expect(text).toContain('All 2 Open 0 Filled 2 Part-filled 0 Not filled 0 Cancelled 0 Rejected 0 Not found 0')
  })

  it('9b A1, A2: no PAPER badge in the title; the Mode filter at the top right, All by default', () => {
    const { html, text } = draw()
    expect(text).toMatch(/^ Orders Every order sent/)
    expect(html).toContain('aria-label="Mode"')
    expect(text).toContain('Mode All Live Paper')
    expect(html).toMatch(/aria-pressed="true"[^>]*>All</)
  })

  it('an opening that sent no order is listed with why (rule C4)', () => {
    const { text } = draw()
    expect(text).toContain('Openings that sent no order')
    expect(text).toContain('10:45:02.311 BANKNIFTY EMA Band #1 PAPER D-5196 · Enter Long Margin short ₹71,40,600.00 needed, ₹62,95,166.75 available: ₹8,45,433.25 missing the run paused')
  })

  it('9b C5: a live run’s opening that sent nothing shows the broker’s figures', () => {
    const live = notSent({ mode: 'live', run_id: LIVE_RUN.run_id, run_label: 'NIFTY ADC TF #2', decision_id: 6120, at: '2026-12-17T04:29:01.512Z', margin_required: '113120.00', margin_available: '98450.10', missing: '14669.90' })
    const { text } = draw({ page: ordersPage({ sent_nothing: [live] }) })
    expect(text).toContain('09:59:01.512 NIFTY ADC TF #2 LIVE D-6120 · Enter Long Margin short ₹1,13,120.00 needed, ₹98,450.10 available at the broker: ₹14,669.90 missing the run paused')
  })

  it('an order open waits for its price: the fill check time, no price yet (rule C2)', () => {
    const open = paperOrder({ contract: 'NIFTY 22 Dec 24300 CE', side: 'sell', what_for: 'Reverse to Short: open the Short', trade: 4, status: 'open', filled_at: null, price: null, waited_ms: null, check_at: '2026-12-15T03:45:14.259Z', sent_at: '2026-12-15T03:45:04.259Z', latency_us: 4_250_000 })
    const { text } = draw({ page: ordersPage({ rows: [open], total: 1, summary: { ...ordersPage().summary, orders: 1, filled: 0, open: 1 } }) })
    expect(text).toContain('Sell 27 1,755 units 1 of 2 At the best bid paper ledger Open waiting for a bid · fill check 09:15:14 —')
    expect(text).toContain('Open 1')
  })

  it('not filled at its 10 s check, then sent again and filled after waiting for a bid (rule C8)', () => {
    const missed = paperOrder({ run_id: RUN_NAMES[2]!.run_id, run_label: 'BANKNIFTY EMA Band #1', decision_id: 4610, trade: 1, what_for: 'Enter Short', contract: 'BANKNIFTY 29 Dec 54400 CE', side: 'sell', lots: 30, units: 900, status: 'not_filled', filled_at: null, price: null, latency_us: 340_000, latency_why: null, sent_at: '2026-12-15T05:35:04.352Z' })
    const again = paperOrder({ ...missed, order_id: '0193f5a2-0000-7000-8000-00000000d009', attempt: 2, status: 'filled', filled_at: '2026-12-15T05:35:14.702Z', price: '712.35', waited_ms: 347, latency_us: 10_340_000, latency_why: 'sent again after its check', sent_at: '2026-12-15T05:35:14.355Z' })
    const { text, html } = draw({ page: ordersPage({ rows: [again, missed], total: 2, sent_nothing: [] }) })
    expect(text).toContain(
      '11:05:14.355 BANKNIFTY EMA Band #1 PAPER D-4610 · trade 1 Enter Short BANKNIFTY 29 Dec 54400 CE Sell 30 900 units 1 of 2 2nd try At the best bid paper ledger Filled 11:05:14.702 · waited 0.35 s for a bid 712.35 10.34 s sent again after its check',
    )
    expect(text).toContain('11:05:04.352 BANKNIFTY EMA Band #1 PAPER D-4610 · trade 1 Enter Short BANKNIFTY 29 Dec 54400 CE Sell 30 900 units 1 of 2 At the best bid paper ledger Not filled no bid · cancelled at its 10 s check — 340 ms')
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
    const { text } = draw({ page: ordersPage({ rows: [], total: 0, sent_nothing: [], summary: NO_ORDERS }) })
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

  // ---- 9b: the live run's orders (the previews' Thu 17 Dec, NIFTY ADC TF #2 with 1 lot; Fri 18 Dec with 5 lots)

  const LIVE_DAY = '2026-12-17'
  const liveDay = (rows: ReturnType<typeof liveOrder>[], summary: Partial<OrdersSummary>) =>
    draw({ day: LIVE_DAY, today: LIVE_DAY, days: [LIVE_DAY], page: ordersPage({ day: LIVE_DAY, runs: [...RUN_NAMES, LIVE_RUN], rows, total: rows.length, sent_nothing: [], summary: { ...NO_ORDERS, ...summary } }) })

  it('9b C1, C4: today with All: the live orders with their badge, the limit and where it came from, the try, the broker’s order number, fill time and answer time, beside paper', () => {
    const hedge = paperOrder({ sent_at: '2026-12-17T03:46:00.230Z', decision_id: 6075, trade: 4, what_for: 'Hedge sale at 09:16', contract: 'NIFTY 22 Dec 25050 CE', side: 'sell', lots: 19, units: 1235, child: 2, filled_at: '2026-12-17T03:46:00.231Z', price: '7.40', latency_us: 230_000, latency_why: null })
    const { text, html } = liveDay([livePutOrder(), liveOrder(), hedge], {
      orders: 3,
      live: 2,
      filled: 3,
      within_target: 2,
      slowest: { run_id: LIVE_RUN.run_id, decision_id: 6120, leg: 'put', latency_us: 1_289_000, why: 'after the call filled' },
    })
    expect(text).toContain(
      '09:59:01.648 NIFTY ADC TF #2 LIVE D-6120 · trade 1 Enter Long NIFTY 22 Dec 24300 CE Buy 1 65 units 1 of 1 try 1 of 3 Limit 184.30 best ask 182.45 + 1% Filled broker 2190766863 182.45 at 09:59:02.655 236 ms broker 85 ms',
    )
    // the put goes once the call is bought (plan rule 2): amber, with why
    expect(text).toContain(
      '09:59:02.701 NIFTY ADC TF #2 LIVE D-6120 · trade 1 Enter Long NIFTY 22 Dec 24300 PE Sell 1 65 units 1 of 1 try 1 of 3 Limit 168.35 best bid 170.10 − 1% Filled broker 2190766871 170.10 at 09:59:03.664 1.29 s after the call filled · broker 71 ms',
    )
    expect(html).toMatch(/text-warning">1\.29 s</)
    expect(text).toContain('09:16:00.230 NIFTY EMA Band #1 PAPER D-6075 · trade 4 Hedge sale at 09:16 NIFTY 22 Dec 25050 CE Sell 19 1,235 units 2 of 2 At the best bid paper ledger Filled 09:16:00.231 7.40 230 ms')
    expect(text).toContain('3 orders: 2 live, 1 paper 3 filled')
    expect(text).toContain('2 of 3 within the 500 ms target; slowest 1.29 s ( D-6120 ’s put: after the call filled)')
  })

  it('9b C2 (Q-22): not filled by its check, each try its own row with its own broker number, then a market order after 2 limit tries, as stored before ALG-23', () => {
    const tryOne = livePutOrder({ status: 'not_filled', filled_at: null, price: null, cancelled_at: '2026-12-17T04:29:13.141Z' }, { state: 'cancelled', filled_lots: 0, executions: 0 })
    const tryTwo = livePutOrder(
      { order_id: '0193f5a2-0000-7000-8000-00000000e003', sent_at: '2026-12-17T04:29:13.355Z', attempt: 2, status: 'not_filled', filled_at: null, price: null, cancelled_at: '2026-12-17T04:29:23.704Z', latency_us: 11_943_000, latency_why: 'try 2, after its check' },
      { limit_price: '166.20', best_price: '167.90', broker_order_id: '2190767215', state: 'cancelled', filled_lots: 0, executions: 0, answered_us: 77_000 },
    )
    const market = livePutOrder(
      { order_id: '0193f5a2-0000-7000-8000-00000000e004', sent_at: '2026-12-17T04:29:23.912Z', attempt: 3, filled_at: '2026-12-17T04:29:24.068Z', price: '165.40', latency_us: 22_500_000, latency_why: 'try 3, after its check' },
      { order_type: 'market', limit_price: null, best_price: null, room_percent: null, limit_tries_before: 2, broker_order_id: '2190767349', answered_us: 64_000 },
    )
    const { text, html } = liveDay([market, tryTwo, tryOne, liveOrder()], { orders: 4, live: 4, filled: 2, not_filled: 2, within_target: 1 })
    expect(text).toContain('1 of 1 try 3 of 3 Market after 2 limit tries Filled broker 2190767349 165.40 at 09:59:24.068 22.50 s try 3, after its check · broker 64 ms')
    expect(text).toContain('09:59:13.355 NIFTY ADC TF #2 LIVE D-6120 · trade 1 Enter Long NIFTY 22 Dec 24300 PE Sell 1 65 units 1 of 1 try 2 of 3 Limit 166.20 best bid 167.90 − 1% Not filled broker 2190767215 · cancelled at its check, 09:59:23.704 — 11.94 s try 2, after its check · broker 77 ms')
    expect(text).toContain('try 1 of 3 Limit 168.35 best bid 170.10 − 1% Not filled broker 2190766871 · cancelled at its check, 09:59:13.141 —')
    expect(html.match(/text-destructive/g)?.length).toBeGreaterThanOrEqual(2)
    expect(text).toContain('4 orders, all live 2 filled 0 part-filled 0 open 2 not filled')
    expect(text).toContain('All 4 Open 0 Filled 2 Part-filled 0 Not filled 2')
  })

  it('9b C2: rejected by the broker in its own words, never sent again; the lone call sold back', () => {
    const rejected = livePutOrder({ status: 'rejected', filled_at: null, price: null, cancelled_at: '2026-12-17T04:29:02.789Z' }, { state: 'rejected', detail: 'Rejected: risk check', filled_lots: 0, executions: 0 })
    const lone = liveOrder(
      { order_id: '0193f5a2-0000-7000-8000-00000000e005', sent_at: '2026-12-17T04:29:03.702Z', what_for: 'Lone leg squared off', side: 'sell', filled_at: '2026-12-17T04:29:04.661Z', price: '181.90', latency_us: 2_290_000, latency_why: 'after the put was rejected' },
      { limit_price: '180.05', best_price: '181.90', broker_order_id: '2190767102', answered_us: 69_000 },
    )
    const { text } = liveDay([lone, rejected, liveOrder()], { orders: 3, live: 3, filled: 2, rejected: 1, within_target: 1 })
    expect(text).toContain('Rejected broker 2190766871: “Rejected: risk check” · never sent again —')
    expect(text).toContain('09:59:03.702 NIFTY ADC TF #2 LIVE D-6120 · trade 1 Lone leg squared off NIFTY 22 Dec 24300 CE Sell 1 65 units 1 of 1 try 1 of 3 Limit 180.05 best bid 181.90 − 1% Filled broker 2190767102 181.90 at 09:59:04.661 2.29 s after the put was rejected · broker 69 ms')
    expect(text).toContain('Rejected 1')
    expect(text).toContain('1 rejected')
  })

  it('9b C2: part-filled, 3 of 5 lots in two executions, the rest cancelled at its check and sent again as try 2', () => {
    const part = liveOrder(
      { sent_at: '2026-12-18T04:42:01.639Z', decision_id: 6588, trade: 2, what_for: 'Enter Short', contract: 'NIFTY 22 Dec 24250 PE', lots: 5, units: 325, status: 'part_filled', filled_at: '2026-12-18T04:42:02.744Z', price: '151.10', cancelled_at: '2026-12-18T04:42:12.030Z', latency_us: 231_000 },
      { limit_price: '152.65', best_price: '151.10', broker_order_id: '2190812574', state: 'cancelled', filled_lots: 3, executions: 2, answered_us: 88_000 },
    )
    const { text } = liveDay([part], { orders: 1, live: 1, part_filled: 1, within_target: 1 })
    expect(text).toContain('Buy 5 325 units 1 of 1 try 1 of 3 Limit 152.65 best ask 151.10 + 1% Part-filled 3 of 5 lots · broker 2190812574 · the rest cancelled at its check, 10:12:12.030 151.10 2 executions 231 ms broker 88 ms')
    expect(text).toContain('1 order, live 0 filled 1 part-filled')
    expect(text).toContain('Part-filled 1')
  })

  it('9b C2: the broker’s other states: no answer yet, open at the broker with its check, looked up by its tag, found, not found', () => {
    const waiting = { filled_at: null, price: null, latency_us: 236_000 }
    const status = (row: ReturnType<typeof liveOrder>) => draw({ page: ordersPage({ rows: [row], total: 1, sent_nothing: [] }) }).text
    expect(status(liveOrder({ ...waiting, status: 'sent' }, { state: null, broker_order_id: null, filled_lots: 0, executions: 0, answered_us: null }))).toContain('Sent waiting for the broker’s answer —')
    expect(status(liveOrder({ ...waiting, status: 'open', check_at: '2026-12-17T04:29:11.648Z' }, { state: 'open', filled_lots: 0, executions: 0 }))).toContain('Open at the broker · broker 2190766863 · check at 09:59:11 —')
    expect(status(liveOrder({ ...waiting, status: 'open' }, { state: 'outcome_unknown', broker_order_id: null, filled_lots: 0, executions: 0, answered_us: null }))).toContain('No answer looking it up at the broker by its tag —')
    expect(status(liveOrder({ ...waiting, status: 'open', lots: 5, check_at: '2026-12-17T04:29:11.648Z' }, { state: 'found', filled_lots: 2, executions: 1 }))).toContain('Open 2 of 5 lots filled · broker 2190766863 · found by its tag · check at 09:59:11')
    const lost = status(liveOrder({ ...waiting, status: 'not_found' }, { state: 'not_found', broker_order_id: null, filled_lots: 0, executions: 0, answered_us: null }))
    expect(lost).toContain('Not found no answer, and not at the broker by its tag · the run needs attention —')
  })

  it('9b A2: Live picked before any run went live says how a run goes live, with the way to New strategy run', () => {
    const { text } = draw({ mode: 'live', page: ordersPage({ rows: [], total: 0, sent_nothing: [], summary: NO_ORDERS }) })
    expect(text).toContain('No live run on CLIENT-04 yet')
    expect(text).toContain('A run trades live once live trading is on (the switch in the header) and the run is started with Mode Live on New strategy run, with 1 lot first. Paper orders show with All or Paper.')
    expect(text).toContain('New strategy run')
    // with a live run on the account, an empty day says only that
    const quiet = draw({ mode: 'live', page: ordersPage({ runs: [...RUN_NAMES, LIVE_RUN], rows: [], total: 0, sent_nothing: [], summary: NO_ORDERS }) }).text
    expect(quiet).toContain('No live orders today yet')
    expect(quiet).not.toContain('No live run on CLIENT-04 yet')
  })
})
