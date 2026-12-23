// Made-up records for the screen tests of Orders, Trades and Trade history (the approved 8b previews' sample story:
// Tue 15 Dec 2026, a NIFTY expiry day, paper period from Mon 7 Dec on CLIENT-04; and the 9b previews' live run, NIFTY ADC
// TF #2 with 1 lot on Thu 17 Dec 2026). No real client, account, order, trade number or price.
import type {
  DecisionView,
  LegOrder,
  LiveOrderView,
  NotSent,
  OrdersPage,
  RollLog,
  RollRow,
  RunName,
  RunOrderRow,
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
export const LIVE_ID = '0193f5a2-0000-7000-8000-000000000005'

export const RUN_NAMES: RunName[] = [
  { run_id: ADC_ID, run_number: 1, label: 'NIFTY ADC TF #1', instrument: 'NIFTY', stopped: false, mode: 'paper' },
  { run_id: EMA_ID, run_number: 2, label: 'NIFTY EMA Band #1', instrument: 'NIFTY', stopped: false, mode: 'paper' },
  { run_id: BANK_ID, run_number: 3, label: 'BANKNIFTY EMA Band #1', instrument: 'BANKNIFTY', stopped: false, mode: 'paper' },
  { run_id: SENSEX_ID, run_number: 4, label: 'SENSEX ADC TF #1', instrument: 'SENSEX', stopped: true, mode: 'paper' },
]

/** 9b: the account's live run, 1 lot (65 units), from Thu 17 Dec 09:58. */
export const LIVE_RUN: RunName = { run_id: LIVE_ID, run_number: 5, label: 'NIFTY ADC TF #2', instrument: 'NIFTY', stopped: false, mode: 'live' }

/** NIFTY EMA Band #1's reverse to Short at the 09:15 open (D-5092): the PE of the Long bought back at 09:15:04.118. */
export const paperOrder = (over: Partial<RunOrderRow> = {}): RunOrderRow => ({
  order_id: '0193f5a2-0000-7000-8000-00000000d001',
  mode: 'paper',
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
  live: null,
  ...over,
})

/** What the broker did with NIFTY ADC TF #2's call buy (9b C1, C2, C4): a limit from the best ask + 1%, filled in one execution. */
export const liveView = (over: Partial<LiveOrderView> = {}): LiveOrderView => ({
  order_type: 'limit',
  limit_price: '184.30',
  best_price: '182.45',
  room_percent: '1',
  tries_at_most: 3,
  limit_tries_before: 0,
  broker_order_id: '2190766863',
  state: 'filled',
  detail: null,
  filled_lots: 1,
  executions: 1,
  answered_us: 85_000,
  ...over,
})

/** NIFTY ADC TF #2's Enter Long on the 09:58 candle (D-6120, message at 09:59:01.412): the call bought first. */
export const liveOrder = (over: Partial<RunOrderRow> = {}, live: Partial<LiveOrderView> = {}): RunOrderRow => ({
  order_id: '0193f5a2-0000-7000-8000-00000000e001',
  mode: 'live',
  sent_at: '2026-12-17T04:29:01.648Z',
  run_id: LIVE_ID,
  run_label: 'NIFTY ADC TF #2',
  decision_id: 6120,
  trade: 1,
  what_for: 'Enter Long',
  contract: 'NIFTY 22 Dec 24300 CE',
  side: 'buy',
  lots: 1,
  units: 65,
  child: 1,
  children: 1,
  attempt: 1,
  status: 'filled',
  filled_at: '2026-12-17T04:29:02.655Z',
  price: '182.45',
  waited_ms: null,
  check_at: null,
  cancelled_at: null,
  latency_us: 236_000,
  latency_why: null,
  live: liveView(live),
  ...over,
})

/** The put sale after the call filled: a limit from the best bid − 1%, 1.289 s after the message (buy leg first). */
export const livePutOrder = (over: Partial<RunOrderRow> = {}, live: Partial<LiveOrderView> = {}): RunOrderRow =>
  liveOrder(
    {
      order_id: '0193f5a2-0000-7000-8000-00000000e002',
      sent_at: '2026-12-17T04:29:02.701Z',
      contract: 'NIFTY 22 Dec 24300 PE',
      side: 'sell',
      filled_at: '2026-12-17T04:29:03.664Z',
      price: '170.10',
      latency_us: 1_289_000,
      latency_why: 'after the call filled',
      ...over,
    },
    { limit_price: '168.35', best_price: '170.10', broker_order_id: '2190766871', answered_us: 71_000, ...live },
  )

/** BANKNIFTY EMA Band #1's Enter Long at 10:45:02 that sent nothing: margin short. */
export const notSent = (over: Partial<NotSent> = {}): NotSent => ({
  at: '2026-12-15T05:15:02.311Z',
  mode: 'paper',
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
  margin_not_known: false,
  orders: 8,
  filled: 8,
  ...over,
})

export const ordersPage = (over: Partial<OrdersPage> = {}): OrdersPage => ({
  account_id: ACCOUNT_ID,
  day: '2026-12-15',
  runs: RUN_NAMES,
  summary: { orders: 2, live: 0, filled: 2, open: 0, part_filled: 0, not_filled: 0, cancelled: 0, rejected: 0, not_found: 0, sent_nothing: 1, within_target: 0, slowest: { run_id: EMA_ID, decision_id: 5092, leg: 'put', latency_us: 4_110_000, why: 'fresh prices at the open' } },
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
  mode: 'paper',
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
  trade_number: null,
  broker_order_id: null,
  tries_at_most: null,
  order_lots: null,
  lots_so_far: null,
  execution: null,
  ...over,
})

/** The broker's execution of NIFTY ADC TF #2's call buy (9b D1): trade 3308927, 1.007 s after sending. */
export const liveFill = (over: Partial<TradeFillRow> = {}): TradeFillRow => ({
  fill_id: '0193f5a2-0000-7000-8000-00000000f101',
  mode: 'live',
  filled_at: '2026-12-17T04:29:02.655Z',
  run_id: LIVE_ID,
  run_label: 'NIFTY ADC TF #2',
  decision_id: 6120,
  trade: 1,
  contract: 'NIFTY 22 Dec 24300 CE',
  side: 'bought',
  lots: 1,
  units: 65,
  price: '182.45',
  quote: 'execution',
  quote_at: null,
  spot: null,
  order_id: '0193f5a2-0000-7000-8000-00000000e001',
  sent_at: '2026-12-17T04:29:01.648Z',
  child: 1,
  children: 1,
  attempt: 1,
  after_sending_ms: 1007,
  trade_number: '3308927',
  broker_order_id: '2190766863',
  tries_at_most: 3,
  order_lots: 1,
  lots_so_far: 1,
  execution: 1,
  ...over,
})

export const tradesPage = (over: Partial<TradesPage> = {}): TradesPage => ({
  account_id: ACCOUNT_ID,
  day: '2026-12-15',
  runs: RUN_NAMES,
  summary: { fills: 1, live: 0, matched: 1, orders: 1, settlements: 0, taken: 0, orders_without_fill: 0 },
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
  mode: 'paper',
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

/** NIFTY ADC TF #2's trade 1 (9b E1): Long 09:59:03 to 14:26:03 on Thu 17 Dec, +34.70 points, +₹1,625.00. */
export const liveTrade = (over: Partial<TradeRow> = {}): TradeRow =>
  tradeRow({
    run_id: LIVE_ID,
    run_label: 'NIFTY ADC TF #2',
    mode: 'live',
    number: 1,
    direction: 'long',
    opened_by: 'entry',
    entry_decision: 6120,
    entered_at: '2026-12-17T04:29:03Z',
    entry_spot: '24296.40',
    exited_at: '2026-12-17T08:56:03Z',
    exit_spot: '24331.10',
    exit_decision: 6391,
    exit_reason: 'flat',
    exit_words: 'Flat message',
    lasted: { hours: 4, minutes: 27, trading_days: null },
    hedges: 0,
    hedges_pnl: '0',
    points: '34.70',
    pnl: '1625.00',
    ...over,
  })

export const runResult = (over: Partial<RunResult> = {}): RunResult => ({
  run_id: ADC_ID,
  run_label: 'NIFTY ADC TF #1',
  mode: 'paper',
  lines: [{ mode: 'paper', finished: 3, won: 2, lost: 1, pnl: '-41291.25' }],
  open_trade: 4,
  open_direction: 'long',
  open_pnl: '118618.50',
  has_open_trade: true,
  now_words: 'Long',
  status: 'following',
  stopped_at: null,
  ...over,
})

const paperLine = (finished: number, won: number, lost: number, pnl: string) => [{ mode: 'paper' as const, finished, won, lost, pnl }]

export const RESULTS: RunResult[] = [
  runResult(),
  runResult({ run_id: EMA_ID, run_label: 'NIFTY EMA Band #1', lines: paperLine(3, 1, 2, '38421.50'), open_direction: 'short', open_pnl: '-25415.00', now_words: 'Short' }),
  runResult({ run_id: BANK_ID, run_label: 'BANKNIFTY EMA Band #1', lines: paperLine(1, 0, 1, '-8475.00'), open_trade: null, open_direction: null, open_pnl: null, has_open_trade: false, now_words: 'Paused · margin short', status: 'paused' }),
  runResult({ run_id: SENSEX_ID, run_label: 'SENSEX ADC TF #1', lines: paperLine(1, 0, 1, '-101325.00'), open_trade: null, open_direction: null, open_pnl: null, has_open_trade: false, now_words: 'Stopped · max loss', status: 'stopped', stopped_at: '2026-12-10T08:52:06Z' }),
]

/** 9b: NIFTY ADC TF #2's results card: one live trade won, holding nothing since 14:26. */
export const LIVE_RESULT: RunResult = runResult({
  run_id: LIVE_ID,
  run_label: 'NIFTY ADC TF #2',
  mode: 'live',
  lines: [{ mode: 'live', finished: 1, won: 1, lost: 0, pnl: '1625.00' }],
  open_trade: null,
  open_direction: null,
  open_pnl: null,
  has_open_trade: false,
  now_words: 'Flat',
})

export const tradeHistory = (over: Partial<TradeHistory> = {}): TradeHistory => ({
  account_id: ACCOUNT_ID,
  period: { number: 1, started_at: '2026-12-07T04:11:00Z' },
  from: '2026-12-07',
  to: '2026-12-15',
  runs: RUN_NAMES,
  first_live: null,
  results: RESULTS,
  summaries: [{ mode: 'paper', trades: 2, won: 1, lost: 1, pnl: '201263.00', average: '100631.50', best: '302588.00', worst: '-101325.00' }],
  ties: [{ mode: 'paper', finished: '201263.00', inside_open: '242742.50', outside: '0', ledger: '444005.50', since: '2026-12-07T04:11:00Z' }],
  rows: [tradeRow(), maxLossTrade()],
  outside: [],
  total: 2,
  page: 0,
  page_rows: 100,
  ...over,
})

export const tradeLeg = (over: Partial<TradeLeg> = {}): TradeLeg => ({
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
  orders: [],
  ...over,
})

export const step = (over: Partial<TradeStep>): TradeStep => ({ kind: 'entry', number: null, decisions: [2803], at: '2026-12-10T08:35:12Z', until: '2026-12-10T08:35:12Z', legs: [], spot: null, margin: null, margin_available: null, margin_not_known: false, booked: '0', ...over })

/** What made NIFTY EMA Band #1's trade 3: its entry, one hedge sold after the trade ended, its exit. */
export const tradeDetail = (over: Partial<TradeDetail> = {}): TradeDetail => ({
  trade: {
    run_id: EMA_ID,
    run_label: 'NIFTY EMA Band #1',
    mode: 'paper',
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

/** A live leg's order (9b E4): the call bought at its first try, broker order 2190766863, trade 3308927. */
export const legOrder = (over: Partial<LegOrder> = {}): LegOrder => ({
  order_type: 'limit',
  limit_price: '184.30',
  best_price: '182.45',
  room_percent: '1',
  try_number: 1,
  tries_at_most: 3,
  broker_order_id: '2190766863',
  trade_numbers: ['3308927'],
  ...over,
})

/** What made NIFTY ADC TF #2's trade 1 (9b E4): the entry at 09:59:03 and the exit on the Flat message at 14:26:03. */
export const liveTradeDetail = (): TradeDetail => ({
  trade: {
    run_id: LIVE_ID,
    run_label: 'NIFTY ADC TF #2',
    mode: 'live',
    number: 1,
    direction: 'long',
    opened_by: 'entry',
    entered_at: '2026-12-17T04:29:03Z',
    entry_spot: '24296.40',
    exited_at: '2026-12-17T08:56:03Z',
    exit_spot: '24331.10',
    exit_words: 'Flat message',
    booked: '1625.00',
    hedges_pnl: '0',
  },
  steps: [
    step({
      decisions: [6120],
      at: '2026-12-17T04:29:03Z',
      until: '2026-12-17T04:29:03Z',
      spot: '24296.40',
      margin: '113120.00',
      margin_available: '1842310.40',
      legs: [
        tradeLeg({ contract: 'NIFTY 22 Dec 24300 CE', lots: 1, order_lots: [1], units: 65, price: '182.45', quote: 'execution', decision_id: 6120, orders: [legOrder()] }),
        tradeLeg({
          contract: 'NIFTY 22 Dec 24300 PE',
          side: 'sold',
          lots: 1,
          order_lots: [1],
          units: 65,
          price: '170.10',
          quote: 'execution',
          decision_id: 6120,
          orders: [legOrder({ limit_price: '168.35', best_price: '170.10', broker_order_id: '2190766871', trade_numbers: ['3308951'] })],
        }),
      ],
    }),
    step({
      kind: 'exit',
      decisions: [6391],
      at: '2026-12-17T08:56:03Z',
      until: '2026-12-17T08:56:03Z',
      spot: '24331.10',
      legs: [
        tradeLeg({
          contract: 'NIFTY 22 Dec 24300 PE',
          lots: 1,
          order_lots: [1],
          units: 65,
          price: '157.85',
          quote: 'execution',
          booked: '796.25',
          decision_id: 6391,
          closes: true,
          orders: [legOrder({ limit_price: '159.45', best_price: '157.85', broker_order_id: '2190771240', trade_numbers: ['3315502'] })],
        }),
        tradeLeg({
          contract: 'NIFTY 22 Dec 24300 CE',
          side: 'sold',
          lots: 1,
          order_lots: [1],
          units: 65,
          price: '195.20',
          quote: 'execution',
          booked: '828.75',
          decision_id: 6391,
          closes: true,
          orders: [legOrder({ limit_price: '193.20', best_price: '195.20', broker_order_id: '2190771251', trade_numbers: ['3315517'] })],
        }),
      ],
      booked: '1625.00',
    }),
  ],
})

/** NIFTY ADC TF #1's trade 4 rolled at Tuesday's 13:30. */
export const rollRow = (over: Partial<RollRow> = {}): RollRow => ({
  decision_id: 5459,
  at: '2026-12-15T08:00:00Z',
  run_id: ADC_ID,
  run_label: 'NIFTY ADC TF #1',
  mode: 'paper',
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
  failed_order: null,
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
