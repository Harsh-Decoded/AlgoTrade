// Made-up logs for the screen tests of Logs and alerts, the bell, the Live log and Settings (the approved 8c previews'
// sample story: Tue 15 Dec 2026, a NIFTY expiry day; D-5092 reverses NIFTY EMA Band #1 to Short at the 09:15 open on
// the message kept from Monday 15:30, D-5196 finds BANKNIFTY EMA Band #1 short of margin). No real client, account or
// price.
import type {
  AlertsPage,
  AuditPage,
  AuditRow,
  BellSummary,
  ChainOrder,
  ChainStep,
  DecisionChain,
  DecisionLine,
  DecisionsPage,
  KeptAlert,
  LogLine,
  LogPage,
  StrikeCandidate,
} from '@/lib/engine/types'
import { BANK_ID, EMA_ID } from './records'

export const TRACE = '5c1e93fa-0d2b-4c6e-9a51-7f30b2c4d8e1'

export const keptAlert = (over: Partial<KeptAlert> = {}): KeptAlert => ({
  notice_id: 41,
  at: '2026-12-15T05:15:02.311Z',
  level: 'error',
  title: 'BANKNIFTY EMA Band #1 paused: margin short',
  text: 'Enter Long needs ₹71,40,600.00; the paper ledger has ₹62,95,166.75. Add paper money or lower the lots, then Resume.',
  link: { label: 'Open the run', href: `/running?run=${BANK_ID}` },
  test: false,
  ...over,
})

/** Today's two alerts and yesterday's holiday file reminder, newest first. */
export const ALERTS: KeptAlert[] = [
  keptAlert(),
  keptAlert({
    notice_id: 40,
    at: '2026-12-15T03:31:00.402Z',
    level: 'warning',
    title: 'Signals late: ADC TF on NIFTY',
    text: 'No message for 1 min 30 s; the run squares off after 5 min without one.',
    link: { label: 'Open the run', href: '/running' },
  }),
  keptAlert({
    notice_id: 39,
    at: '2026-12-14T02:55:00.000Z',
    level: 'warning',
    title: 'The 2027 holiday file is missing',
    text: 'Add the exchanges’ 2027 holidays before 1 Jan 2027, or the app will not trade then.',
    link: { label: 'Instruments', href: '/instruments' },
  }),
]

export const alertsPage = (over: Partial<AlertsPage> = {}): AlertsPage => ({
  rows: ALERTS,
  counts: { all: 3, urgent: 1, warnings: 2 },
  total: 3,
  page: 0,
  page_rows: 100,
  ...over,
})

export const bellSummary = (over: Partial<BellSummary> = {}): BellSummary => ({ newest: ALERTS, unseen: 1, urgent: true, ...over })

const message = { decision_id: 5090, strategy: 'EMA Band', instrument: 'NIFTY', side: 'short', candle_time: '2026-12-14T09:55:00Z', received_at: '2026-12-14T10:00:02.104Z' }

/** D-5092: the reverse at the open on the kept message D-5090. */
export const reverseLine = (over: Partial<DecisionLine> = {}): DecisionLine => ({
  decision_id: 5092,
  at: '2026-12-15T03:45:00.006Z',
  trigger: 'kept_message',
  asked: 'short',
  message,
  action: 'reverse_to_short',
  reason: 'side_differs',
  runs: [{ run_id: EMA_ID, label: 'NIFTY EMA Band #1', held: 'long', action: 'reverse_to_short', reason: 'side_differs', outcome: 'placed', missing: null, detail: null }],
  ...over,
})

/** D-5196: Enter Long on BANKNIFTY, short of margin. */
export const marginShortLine = (over: Partial<DecisionLine> = {}): DecisionLine => ({
  decision_id: 5196,
  at: '2026-12-15T05:15:01.877Z',
  trigger: 'message',
  asked: 'long',
  message: { decision_id: 5196, strategy: 'EMA Band', instrument: 'BANKNIFTY', side: 'long', candle_time: '2026-12-15T05:05:00Z', received_at: '2026-12-15T05:15:01.874Z' },
  action: 'trade',
  reason: 'side_differs',
  runs: [{ run_id: BANK_ID, label: 'BANKNIFTY EMA Band #1', held: 'flat', action: 'enter_long', reason: 'side_differs', outcome: 'margin_short', missing: '845433.25', detail: null }],
  ...over,
})

/** UTC minutes of 05:mm for the IST minute 11:mm (0 to 28), as the preview's 11:23 candle. */
const utcMinute = (istMinute: number) => String(istMinute + 30).padStart(2, '0')

/** A message with nothing to do: ADC TF holds Long; `minute` is the candle's minute after 11:00 IST. */
export const nothingLine = (n: number, minute: number): DecisionLine => ({
  decision_id: n,
  at: `2026-12-15T05:${utcMinute(minute + 1)}:01.204Z`,
  trigger: 'message',
  asked: 'long',
  message: { decision_id: n, strategy: 'ADC TF', instrument: 'NIFTY', side: 'long', candle_time: `2026-12-15T05:${utcMinute(minute)}:00Z`, received_at: `2026-12-15T05:${utcMinute(minute + 1)}:01.200Z` },
  action: 'no_action',
  reason: 'same_side',
  runs: [{ run_id: '0193f5a2-0000-7000-8000-000000000001', label: 'NIFTY ADC TF #1', held: 'long', action: 'no_action', reason: 'same_side', outcome: null, missing: null, detail: null }],
})

export const decisionsPage = (over: Partial<DecisionsPage> = {}): DecisionsPage => ({
  day: '2026-12-15',
  rows: [marginShortLine(), reverseLine()],
  total: 2,
  nothing_to_do: 154,
  page: 0,
  page_rows: 100,
  first_at: '2026-12-07T04:28:44.710Z',
  ...over,
})

const candidate = (strike: string, call: string, put: string, difference: string, at: string, verdict = 'not_smallest'): StrikeCandidate => ({
  strike,
  call: { price: call, at },
  put: { price: put, at },
  difference,
  verdict,
})

const order = (over: Partial<ChainOrder>): ChainOrder => ({
  order_id: '0193f5a2-0000-7000-8000-00000000d001',
  sent_at: '2026-12-15T03:45:04.118Z',
  contract: 'NIFTY 15 Dec 24150 PE',
  side: 'buy',
  units: 1755,
  lots: 27,
  child: 1,
  attempt: 1,
  latency_us: 4_112_000,
  filled_at: '2026-12-15T03:45:04.119Z',
  price: '3.10',
  quote_at: '2026-12-15T03:45:04.096Z',
  cancelled_at: null,
  cancel_reason: null,
  settlement: false,
  adjustment: false,
  live: null,
  ...over,
})

const REVERSE_STEPS: ChainStep[] = [
  { kind: 'message', at: '2026-12-14T10:00:02.104Z', message, handled_us: 2100, body: '{"side":"short","secret":"[redacted]"}', remote_addr: '52.89.214.238', kept: true, trace_id: '0c41d7e2-aaaa-4bbb-8ccc-000000000001' },
  {
    kind: 'decided',
    at: '2026-12-15T03:45:00.006Z',
    run_id: EMA_ID,
    label: 'NIFTY EMA Band #1',
    trigger: 'timer',
    held: 'long',
    asked: 'short',
    action: 'reverse_to_short',
    reason: 'side_differs',
    latency_us: null,
    trace_id: null,
  },
  {
    kind: 'plan',
    at: '2026-12-15T03:45:03.771Z',
    run_id: EMA_ID,
    label: 'NIFTY EMA Band #1',
    operation: 'reverse_to_short',
    step: 'open_legs',
    what_for: 'Reverse to Short: open the Short',
    outcome: 'placed',
    expiry: '2026-12-22',
    expiry_reason: 'expiry_day',
    spot: '24281.60',
    strike: '24300',
    strike_table: {
      spot: '24281.60',
      atm: '24300',
      chosen: '24300',
      rows: [
        candidate('24100', '312.40', '109.85', '202.55', '2026-12-15T03:45:03.380Z'),
        candidate('24150', '281.95', '129.20', '152.75', '2026-12-15T03:45:03.402Z'),
        candidate('24200', '252.30', '149.60', '102.70', '2026-12-15T03:45:03.517Z'),
        candidate('24250', '223.75', '170.95', '52.80', '2026-12-15T03:45:03.688Z'),
        candidate('24300', '196.10', '194.45', '1.65', '2026-12-15T03:45:03.771Z', 'chosen'),
        candidate('24350', '170.40', '218.80', '48.40', '2026-12-15T03:45:03.590Z'),
        candidate('24400', '146.65', '245.10', '98.45', '2026-12-15T03:45:03.455Z'),
        candidate('24450', '124.90', '273.30', '148.40', '2026-12-15T03:45:03.236Z'),
      ],
    },
    margin_required: '5203520.00',
    margin_available: '6214955.20',
    margin_freed: '5198920.00',
    margin_detail: null,
    planned_orders: 4,
    prepared_ms: 3765,
    trace_id: null,
  },
  {
    kind: 'orders',
    at: '2026-12-15T03:45:04.118Z',
    run_id: EMA_ID,
    label: 'NIFTY EMA Band #1',
    what_for: 'Reverse to Short: close the Long',
    rows: [
      order({}),
      order({ order_id: 'd002', sent_at: '2026-12-15T03:45:04.119Z', units: 1235, lots: 19, child: 2, filled_at: '2026-12-15T03:45:04.121Z' }),
      order({ order_id: 'd003', sent_at: '2026-12-15T03:45:04.150Z', contract: 'NIFTY 15 Dec 24150 CE', side: 'sell', price: '129.65', quote_at: '2026-12-15T03:45:04.140Z', filled_at: '2026-12-15T03:45:04.151Z' }),
      order({ order_id: 'd004', sent_at: '2026-12-15T03:45:04.151Z', contract: 'NIFTY 15 Dec 24150 CE', side: 'sell', units: 1235, lots: 19, child: 2, price: '129.65', quote_at: '2026-12-15T03:45:04.140Z', filled_at: '2026-12-15T03:45:04.152Z' }),
    ],
    trace_id: null,
  },
  {
    kind: 'orders',
    at: '2026-12-15T03:45:04.212Z',
    run_id: EMA_ID,
    label: 'NIFTY EMA Band #1',
    what_for: 'Reverse to Short: open the Short',
    rows: [
      order({ order_id: 'd005', sent_at: '2026-12-15T03:45:04.212Z', contract: 'NIFTY 22 Dec 24300 PE', price: '194.50', quote_at: '2026-12-15T03:45:04.187Z', filled_at: '2026-12-15T03:45:04.213Z' }),
      order({ order_id: 'd006', sent_at: '2026-12-15T03:45:04.213Z', contract: 'NIFTY 22 Dec 24300 PE', units: 1235, lots: 19, child: 2, price: '194.50', quote_at: '2026-12-15T03:45:04.187Z', filled_at: '2026-12-15T03:45:04.214Z' }),
      order({ order_id: 'd007', sent_at: '2026-12-15T03:45:04.259Z', contract: 'NIFTY 22 Dec 24300 CE', side: 'sell', price: '196.05', quote_at: '2026-12-15T03:45:05.211Z', filled_at: '2026-12-15T03:45:05.213Z' }),
      order({ order_id: 'd008', sent_at: '2026-12-15T03:45:04.260Z', contract: 'NIFTY 22 Dec 24300 CE', side: 'sell', units: 1235, lots: 19, child: 2, price: '196.05', quote_at: '2026-12-15T03:45:05.211Z', filled_at: '2026-12-15T03:45:05.214Z' }),
    ],
    trace_id: null,
  },
  {
    kind: 'changed',
    at: '2026-12-15T03:45:05.217Z',
    run_id: EMA_ID,
    label: 'NIFTY EMA Band #1',
    event: 'run.held_short',
    words: 'Short',
    tone: 'ok',
    state_before: 'Reversing to Short',
    state_after: 'Short',
    status_before: 'following',
    status_after: 'following',
    detail: 'both legs filled',
    alert: null,
    trace_id: null,
  },
]

export const reverseChain = (over: Partial<DecisionChain> = {}): DecisionChain => ({
  line: reverseLine(),
  trace_id: TRACE,
  decided_at_open: [],
  steps: REVERSE_STEPS,
  audit: [],
  ...over,
})

export const auditRow = (over: Partial<AuditRow> = {}): AuditRow => ({
  audit_id: 9001,
  at: '2026-12-15T05:54:01.205Z',
  actor: 'system',
  event: 'decision.recorded',
  words: 'Decision recorded',
  mode: 'paper',
  decision_id: 5252,
  details: { action: 'no_action', reason: 'same_side' },
  ...over,
})

export const marginShortChain = (over: Partial<DecisionChain> = {}): DecisionChain => ({
  line: marginShortLine(),
  trace_id: 'a90b14c7-1111-4222-8333-444455556666',
  decided_at_open: [],
  steps: [
    {
      kind: 'message',
      at: '2026-12-15T05:15:01.874Z',
      message: marginShortLine().message!,
      handled_us: 2000,
      body: '{\n  "secret": "[redacted]",\n  "side": "long",\n  "strategy": "EMA Band"\n}',
      remote_addr: '52.89.214.238',
      kept: false,
      trace_id: null,
    },
    {
      kind: 'decided',
      at: '2026-12-15T05:15:01.877Z',
      run_id: BANK_ID,
      label: 'BANKNIFTY EMA Band #1',
      trigger: 'message',
      held: 'flat',
      asked: 'long',
      action: 'enter_long',
      reason: 'side_differs',
      latency_us: 3000,
      trace_id: null,
    },
    {
      kind: 'plan',
      at: '2026-12-15T05:15:02.311Z',
      run_id: BANK_ID,
      label: 'BANKNIFTY EMA Band #1',
      operation: 'enter_long',
      step: 'open_legs',
      what_for: 'Enter Long',
      outcome: 'margin_short',
      expiry: '2026-12-29',
      expiry_reason: 'nearest',
      spot: '54688.40',
      strike: '54700',
      strike_table: {
        spot: '54688.40',
        atm: '54700',
        chosen: '54700',
        rows: [
          candidate('54600', '801.45', '676.20', '125.25', '2026-12-15T05:15:01.633Z'),
          candidate('54700', '742.10', '735.95', '6.15', '2026-12-15T05:15:01.790Z', 'chosen'),
          candidate('54800', '686.30', '797.85', '111.55', '2026-12-15T05:15:01.702Z'),
        ],
      },
      margin_required: '7140600.00',
      margin_available: '6295166.75',
      margin_freed: '0',
      margin_detail: null,
      planned_orders: 4,
      prepared_ms: 4,
      trace_id: null,
    },
    {
      kind: 'changed',
      at: '2026-12-15T05:15:02.311Z',
      run_id: BANK_ID,
      label: 'BANKNIFTY EMA Band #1',
      event: 'run.paused',
      words: 'Paused: margin short',
      tone: 'error',
      state_before: 'Nothing held',
      state_after: 'Nothing held',
      status_before: 'following',
      status_after: 'paused:margin_short',
      detail: 'holds nothing',
      alert: 'BANKNIFTY EMA Band #1 paused: margin short',
      trace_id: null,
    },
  ],
  audit: [
    auditRow({ audit_id: 8101, at: '2026-12-15T05:15:01.874Z', actor: 'tradingview', event: 'alert.received', words: 'Alert received: EMA Band · BANKNIFTY · Long', decision_id: 5196, details: { strategy: 'EMA Band', side: 'long' } }),
    auditRow({ audit_id: 8102, at: '2026-12-15T05:15:01.878Z', decision_id: 5196, details: { action: 'trade', reason: 'side_differs' } }),
  ],
  ...over,
})

export const auditPage = (over: Partial<AuditPage> = {}): AuditPage => ({
  day: '2026-12-15',
  rows: [
    auditRow(),
    auditRow({ audit_id: 9000, at: '2026-12-15T05:54:01.201Z', actor: 'tradingview', event: 'alert.received', words: 'Alert received: ADC TF · NIFTY · Long', details: { strategy: 'ADC TF', instrument: 'NIFTY', side: 'long', remote_addr: '52.89.214.238' } }),
    auditRow({ audit_id: 8000, at: '2026-12-15T03:22:14.310Z', actor: 'operator', event: 'broker.logged_in', words: 'Logged in to the broker: client DEMO412; session for today', decision_id: null, details: { name: 'CLIENT-04', purpose: 'log_in' } }),
    auditRow({
      audit_id: 7000,
      at: '2026-12-15T03:20:00.000Z',
      actor: 'operator',
      event: 'receiver.address_changed',
      words: 'Alert address set: alerts.yourdomain.example',
      decision_id: null,
      details: { address: { before: null, after: 'alerts.yourdomain.example:443' } },
    }),
  ],
  counts: { all: 309, operator: 1, system: 155, tradingview: 153 },
  total: 309,
  page: 0,
  page_rows: 100,
  first_at: '2026-12-04T10:26:12.361Z',
  ...over,
})

export const logLine = (over: Partial<LogLine> = {}): LogLine => ({
  offset: 1_904_220,
  at: '2026-12-15T05:54:01.205Z',
  level: 'INFO',
  event: 'decision.recorded',
  message: 'Decision recorded',
  mode: 'paper',
  trace_id: '9f3a2b1c0d4e4f5a8b6c7d8e9f0a1b2c',
  decision_id: 5252,
  run_id: null,
  fields: [
    { name: 'ts', value: '"2026-12-15T05:54:01.205Z"' },
    { name: 'level', value: '"INFO"' },
    { name: 'event', value: '"decision.recorded"' },
    { name: 'decision_id', value: '5252' },
    { name: 'action', value: '"no_action"' },
    { name: 'reason', value: '"same_side"' },
  ],
  text: '{"action":"no_action","decision_id":5252,"event":"decision.recorded","level":"INFO","reason":"same_side","ts":"2026-12-15T05:54:01.205Z"}',
  unreadable: false,
  ...over,
})

export const logPage = (over: Partial<LogPage> = {}): LogPage => ({
  day: '2026-12-15',
  days: ['2026-12-15', '2026-12-14'],
  file: 'app.2026-12-15.log',
  size: 1_992_294,
  lines: [
    logLine(),
    logLine({ offset: 1_903_900, event: 'run.decided', message: 'Run decided on the message', run_id: '0193f5a2-0000-7000-8000-000000000001', fields: [{ name: 'action', value: '"no_action"' }] }),
    logLine({
      offset: 1_903_600,
      level: 'WARN',
      event: 'signals.late',
      message: 'Signals late',
      decision_id: null,
      fields: [{ name: 'strategy', value: '"ADC TF"' }],
    }),
  ],
  older: 1_890_000,
  whole: null,
  ...over,
})
