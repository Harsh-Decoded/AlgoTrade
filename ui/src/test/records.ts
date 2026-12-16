// Made-up records for the screen tests of Orders, Trades and Trade history (the approved 8b previews' sample story:
// Tue 15 Dec 2026, a NIFTY expiry day, paper period from Mon 7 Dec on CLIENT-04). No real client, account or price.
import type {
  DecisionView,
  NotSent,
  OrdersPage,
  PaperOrderRow,
  RollLog,
  RollRow,
  RunName,
  RunResult,
  TradeDetail,
  TradeFillRow,
  TradeHistory,
  TradeLeg,
  TradeRow,
  TradeStep,
  TradesPage,
} from '@/lib/engine/types'

export const ACCOUNT_ID = '0193f5a2-0000-7000-8000-0000000000c1'
export const ADC_ID = '0193f5a2-0000-7000-8000-000000000001'
export const EMA_ID = '0193f5a2-0000-7000-8000-000000000002'
export const BANK_ID = '0193f5a2-0000-7000-8000-000000000003'
export const SENSEX_ID = '0193f5a2-0000-7000-8000-000000000004'

export const RUN_NAMES: RunName[] = [
  { run_id: ADC_ID, run_number: 1, label: 'NIFTY ADC TF #1', instrument: 'NIFTY', stopped: false },
  { run_id: EMA_ID, run_number: 2, label: 'NIFTY EMA Band #1', instrument: 'NIFTY', stopped: false },
  { run_id: BANK_ID, run_number: 3, label: 'BANKNIFTY EMA Band #1', instrument: 'BANKNIFTY', stopped: false },
  { run_id: SENSEX_ID, run_number: 4, label: 'SENSEX ADC TF #1', instrument: 'SENSEX', stopped: true },
]

/** NIFTY EMA Band #1's reverse to Short at the 09:15 open (D-5092): the PE of the Long bought back at 09:15:04.118. */
export const paperOrder = (over: Partial<PaperOrderRow> = {}): PaperOrderRow => ({
  order_id: '0193f5a2-0000-7000-8000-00000000d001',
  sent_at: '2026-12-15T03:45:04.118Z',
  run_id: EMA_ID,
  run_label: 'NIFTY EMA Band #1',
  decision_id: 5092,
  trade: 3,
  what_for: 'Reverse to Short: close the Long',
  contract: 'NIFTY 15 Dec 24150 PE',
  side: 'buy',
  lots: 27,
  units: 1755,
  child: 1,
  children: 2,
  attempt: 1,
  status: 'filled',
  filled_at: '2026-12-15T03:45:04.119Z',
  price: '3.10',
  waited_ms: 1,
  check_at: null,
  cancelled_at: null,
  latency_us: 4_110_000,
  latency_why: 'fresh prices at the open',
  ...over,
})

/** BANKNIFTY EMA Band #1's Enter Long at 10:45:02 that sent nothing: margin short. */
export const notSent = (over: Partial<NotSent> = {}): NotSent => ({
  at: '2026-12-15T05:15:02.311Z',
  run_id: BANK_ID,
  run_label: 'BANKNIFTY EMA Band #1',
  decision_id: 5196,
  what_for: 'Enter Long',
  outcome: 'margin_short',
  margin_required: '7140600.00',
  margin_available: '6295166.75',
  margin_freed: '0',
  missing: '845433.25',
  detail: null,
  ...over,
})

export const decisionView = (over: Partial<DecisionView> = {}): DecisionView => ({
  decision_id: 5092,
  run_id: EMA_ID,
  run_label: 'NIFTY EMA Band #1',
  trigger: 'message',
  decided_at: '2026-12-15T03:45:00.010Z',
  what: 'Reverse to Short',
  prepared_ms: 4100,
  strike: '24300',
  expiry: '2026-12-22',
  call_price: '196.05',
  put_price: '194.50',
  difference: '1.55',
  margin_required: '4205210.00',
  margin_available: '3998120.50',
  margin_freed: '612500.00',
  orders: 8,
  filled: 8,
  ...over,
})

export const ordersPage = (over: Partial<OrdersPage> = {}): OrdersPage => ({
  account_id: ACCOUNT_ID,
  day: '2026-12-15',
  runs: RUN_NAMES,
  summary: { orders: 2, filled: 2, open: 0, not_filled: 0, cancelled: 0, sent_nothing: 1, within_target: 0, slowest: { run_id: EMA_ID, decision_id: 5092, latency_us: 4_110_000, why: 'fresh prices at the open' } },
  sent_nothing: [notSent()],
  decision: null,
  rows: [paperOrder({ order_id: '0193f5a2-0000-7000-8000-00000000d002', sent_at: '2026-12-15T03:45:04.119Z', lots: 19, units: 1235, child: 2, filled_at: '2026-12-15T03:45:04.121Z' }), paperOrder()],
  total: 2,
  page: 0,
  page_rows: 100,
  ...over,
})

/** The fill of the order above: PE bought back at the best ask 3.10, 1 ms after sending. */
export const fillRow = (over: Partial<TradeFillRow> = {}): TradeFillRow => ({
  fill_id: '0193f5a2-0000-7000-8000-00000000f001',
  filled_at: '2026-12-15T03:45:04.119Z',
  run_id: EMA_ID,
  run_label: 'NIFTY EMA Band #1',
  decision_id: 5092,
  trade: 3,
  contract: 'NIFTY 15 Dec 24150 PE',
  side: 'bought',
  lots: 27,
  units: 1755,
  price: '3.10',
  quote: 'ask',
  quote_at: '2026-12-15T03:45:04.002Z',
  spot: null,
  order_id: '0193f5a2-0000-7000-8000-00000000d001',
  sent_at: '2026-12-15T03:45:04.118Z',
  child: 1,
  children: 2,
  attempt: 1,
  after_sending_ms: 1,
  ...over,
})

export const tradesPage = (over: Partial<TradesPage> = {}): TradesPage => ({
  account_id: ACCOUNT_ID,
  day: '2026-12-15',
  runs: RUN_NAMES,
  summary: { fills: 1, matched: 1, settlements: 0, orders_without_fill: 0 },
  rows: [fillRow()],
  total: 1,
  page: 0,
  page_rows: 100,
  ...over,
})

/** NIFTY EMA Band #1's trade 3: Long from Thu 10 Dec 14:05:12, reversed to Short at Tuesday's open. */
export const tradeRow = (over: Partial<TradeRow> = {}): TradeRow => ({
  run_id: EMA_ID,
  run_label: 'NIFTY EMA Band #1',
  number: 3,
  direction: 'long',
  opened_by: 'reverse',
  entry_decision: 2803,
  entered_at: '2026-12-10T08:35:12Z',
  entry_spot: '24150.20',
  exited_at: '2026-12-15T03:45:04Z',
  exit_spot: '24276.85',
  exit_decision: 5092,
  exit_reason: 'reversed',
  exit_words: 'Reversed to Short',
  run_stopped: false,
  lasted: { hours: null, minutes: null, trading_days: 4 },
  rolls: 0,
  hedges: 3,
  hedges_pnl: '-26312.00',
  points: '126.65',
  pnl: '302588.00',
  hedge_still_held: false,
  ...over,
})

/** SENSEX ADC TF #1's trade 1: stopped by max loss. */
export const maxLossTrade = (): TradeRow =>
  tradeRow({
    run_id: SENSEX_ID,
    run_label: 'SENSEX ADC TF #1',
    number: 1,
    direction: 'short',
    opened_by: 'entry',
    entry_decision: 1844,
    entered_at: '2026-12-09T04:02:02Z',
    entry_spot: '79686.35',
    exited_at: '2026-12-10T08:52:06Z',
    exit_spot: '79899.80',
    exit_decision: 2861,
    exit_reason: 'max_loss',
    exit_words: 'Max loss',
    run_stopped: true,
    lasted: { hours: null, minutes: null, trading_days: 2 },
    hedges: 1,
    hedges_pnl: '-3125.00',
    points: '-213.45',
    pnl: '-101325.00',
  })

export const runResult = (over: Partial<RunResult> = {}): RunResult => ({
  run_id: ADC_ID,
  run_label: 'NIFTY ADC TF #1',
  finished: 3,
  won: 2,
  lost: 1,
  pnl: '-41291.25',
  open_trade: 4,
  open_direction: 'long',
  open_pnl: '118618.50',
  has_open_trade: true,
  now_words: 'Long',
  status: 'following',
  stopped_at: null,
  ...over,
})

export const RESULTS: RunResult[] = [
  runResult(),
  runResult({ run_id: EMA_ID, run_label: 'NIFTY EMA Band #1', finished: 3, won: 1, lost: 2, pnl: '38421.50', open_direction: 'short', open_pnl: '-25415.00', now_words: 'Short' }),
  runResult({ run_id: BANK_ID, run_label: 'BANKNIFTY EMA Band #1', finished: 1, won: 0, lost: 1, pnl: '-8475.00', open_trade: null, open_direction: null, open_pnl: null, has_open_trade: false, now_words: 'Paused · margin short', status: 'paused' }),
  runResult({ run_id: SENSEX_ID, run_label: 'SENSEX ADC TF #1', finished: 1, won: 0, lost: 1, pnl: '-101325.00', open_trade: null, open_direction: null, open_pnl: null, has_open_trade: false, now_words: 'Stopped · max loss', status: 'stopped', stopped_at: '2026-12-10T08:52:06Z' }),
]

export const tradeHistory = (over: Partial<TradeHistory> = {}): TradeHistory => ({
  account_id: ACCOUNT_ID,
  period: { number: 1, started_at: '2026-12-07T04:11:00Z' },
  from: '2026-12-07',
  to: '2026-12-15',
  runs: RUN_NAMES,
  results: RESULTS,
  summary: { trades: 2, won: 1, lost: 1, pnl: '201263.00', average: '100631.50', best: '302588.00', worst: '-101325.00' },
  tie: { finished: '201263.00', inside_open: '242742.50', outside: '0', ledger: '444005.50', since: '2026-12-07T04:11:00Z' },
  rows: [tradeRow(), maxLossTrade()],
  outside: [],
  total: 2,
  page: 0,
  page_rows: 100,
  ...over,
})

const tradeLeg = (over: Partial<TradeLeg> = {}): TradeLeg => ({
  contract: 'NIFTY 15 Dec 24150 CE',
  side: 'bought',
  lots: 46,
  order_lots: [27, 19],
  units: 2990,
  price: '141.20',
  quote: 'ask',
  booked: '0',
  decision_id: 2803,
  closes: false,
  ...over,
})

const step = (over: Partial<TradeStep>): TradeStep => ({ kind: 'entry', number: null, decisions: [2803], at: '2026-12-10T08:35:12Z', until: '2026-12-10T08:35:12Z', legs: [], spot: null, margin: null, booked: '0', ...over })

/** What made NIFTY EMA Band #1's trade 3: its entry, one hedge sold after the trade ended, its exit. */
export const tradeDetail = (over: Partial<TradeDetail> = {}): TradeDetail => ({
  trade: {
    run_id: EMA_ID,
    run_label: 'NIFTY EMA Band #1',
    number: 3,
    direction: 'long',
    opened_by: 'reverse',
    entered_at: '2026-12-10T08:35:12Z',
    entry_spot: '24150.20',
    exited_at: '2026-12-15T03:45:04Z',
    exit_spot: '24276.85',
    exit_words: 'Reversed to Short',
    booked: '317687.50',
    hedges_pnl: '-11212.50',
  },
  steps: [
    step({
      spot: '24150.20',
      margin: '4105330.00',
      legs: [tradeLeg(), tradeLeg({ contract: 'NIFTY 15 Dec 24150 PE', side: 'sold', price: '124.65', quote: 'bid' })],
    }),
    step({
      kind: 'hedge',
      number: 1,
      decisions: [4988, 5099],
      at: '2026-12-14T09:45:00Z',
      until: '2026-12-15T03:46:00Z',
      legs: [
        tradeLeg({ contract: 'NIFTY 22 Dec 23500 PE', price: '21.30', decision_id: 4988 }),
        tradeLeg({ contract: 'NIFTY 22 Dec 23500 PE', side: 'sold', price: '17.55', quote: 'bid', booked: '-11212.50', decision_id: 5099, closes: true }),
      ],
      booked: '-11212.50',
    }),
    step({
      kind: 'exit',
      decisions: [5092],
      at: '2026-12-15T03:45:04Z',
      until: '2026-12-15T03:45:04Z',
      spot: '24276.85',
      legs: [
        tradeLeg({ contract: 'NIFTY 15 Dec 24150 PE', price: '3.10', booked: '363434.50', decision_id: 5092, closes: true }),
        tradeLeg({ contract: 'NIFTY 15 Dec 24150 CE', side: 'sold', price: '129.65', quote: 'bid', booked: '-34534.50', decision_id: 5092, closes: true }),
      ],
      booked: '328900.00',
    }),
  ],
  ...over,
})

/** NIFTY ADC TF #1's trade 4 rolled at Tuesday's 13:30. */
export const rollRow = (over: Partial<RollRow> = {}): RollRow => ({
  decision_id: 5459,
  at: '2026-12-15T08:00:00Z',
  run_id: ADC_ID,
  run_label: 'NIFTY ADC TF #1',
  trade: 4,
  direction: 'long',
  from: { expiry: '2026-12-15', strike: '24250', call_price: '60.85', put_price: '1.10', booked: '272772.50', chosen_call: null, chosen_put: null, difference: null },
  to: { expiry: '2026-12-22', strike: '24350', call_price: '186.80', put_price: '201.95', booked: null, chosen_call: '186.75', chosen_put: '202.00', difference: '15.25' },
  lots: 77,
  units: 5005,
  spot: '24306.40',
  trigger: 'timer',
  outcome: 'rolled',
  detail: null,
  missing: null,
  ...over,
})

export const rollLog = (over: Partial<RollLog> = {}): RollLog => ({
  account_id: ACCOUNT_ID,
  from: '2026-12-07',
  to: '2026-12-15',
  runs: RUN_NAMES,
  rows: [rollRow()],
  total: 1,
  page: 0,
  page_rows: 100,
  ...over,
})
