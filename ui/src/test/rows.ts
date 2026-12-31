// Test data builders for the engine's rows (standard 13.8). Fake values only.
import type {
  AlertAddressStatus,
  AlertAddressView,
  AlertRowView,
  CertificateBrief,
  AccountView,
  AccountsStatus,
  BrokerView,
  ContractView,
  MarginView,
  OrderRow,
  PositionRow,
  CheckReport,
  DashboardSnapshot,
  DecisionSummary,
  ExpiryRow,
  ExpiryWindow,
  Health,
  InstrumentDetails,
  InstrumentRow,
  InstrumentOption,
  InstrumentOptions,
  InstrumentsView,
  LastMessageView,
  MarketDataStatus,
  PickView,
  PresetView,
  PricesView,
  ReceiptRow,
  ReceivedDetail,
  ReceivedPage,
  ReceivedRow,
  RunDecisionLine,
  ScriptCopyView,
  SpotRow,
  StrategiesView,
  StrategyHistoryRow,
  StrategyView,
  StrikeRowView,
  ValueView,
} from '@/lib/engine/types'

let next = 0

/** A receipt; any field can be overridden. Defaults to a rejected request with no claimed fields. */
export function receipt(over: Partial<ReceiptRow> = {}): ReceiptRow {
  next += 1
  return {
    receipt_id: `00000000-0000-7000-8000-${String(next).padStart(12, '0')}`,
    received_at: '2026-12-14T05:54:05.112Z',
    outcome: 'rejected',
    reason: 'invalid_json',
    strategy: null,
    instrument: null,
    side: null,
    candle_time: null,
    decision_id: null,
    handled_us: 400,
    decision: null,
    ...over,
  }
}

/** One run's decision on a message; defaults to NIFTY ADC TF #1 holding Long with nothing to do. */
export const runLine = (over: Partial<RunDecisionLine> = {}): RunDecisionLine => ({
  run_id: '0190a5c2-0000-7000-8000-000000000001',
  label: 'NIFTY ADC TF #1',
  held: 'long',
  action: 'no_action',
  reason: 'same_side',
  outcome: null,
  missing: null,
  detail: null,
  ...over,
})

/** A message some run traded on: entered Long, its orders sent. */
export const traded = (lines: RunDecisionLine[] = [runLine({ held: 'flat', action: 'enter_long', reason: 'side_differs', outcome: 'placed' })]): DecisionSummary => ({
  action: 'trade',
  reason: 'side_differs',
  decided_at: '2026-12-14T05:54:05.115Z',
  latency_us: 3100,
  runs: lines,
})

export const noAction = (over: Partial<DecisionSummary> = {}): DecisionSummary => ({
  action: 'no_action',
  reason: 'no_strategy_runs',
  decided_at: '2026-12-14T05:54:05.115Z',
  latency_us: 3100,
  runs: [],
  ...over,
})

/** An accepted DEMO NIFTY Long alert with its No action decision. */
export const accepted = (over: Partial<ReceiptRow> = {}): ReceiptRow =>
  receipt({
    outcome: 'accepted',
    reason: 'accepted',
    strategy: 'DEMO',
    instrument: 'NIFTY',
    side: 'Long',
    candle_time: '2026-12-14T05:53:00Z',
    decision_id: 1046,
    handled_us: 3100,
    decision: noAction(),
    ...over,
  })

export const healthy: Health = {
  database: { state: 'up', since: '2026-12-14T04:40:00Z', server: 'PostgreSQL 18.7 on 127.0.0.1:54329' },
  receiver: 'listening',
  receiver_address: '127.0.0.1:8442/hooks/tradingview',
  recheck_secs: 5,
}

export const databaseLost: Health = {
  database: { state: 'down', since: '2026-12-14T05:54:40Z', problem: 'connection refused' },
  receiver: 'refusing',
  receiver_address: '127.0.0.1:8442/hooks/tradingview',
  recheck_secs: 5,
}

/** A snapshot of 14 Dec 2026 (IST) holding these receipts. */
export function snapshot(receipts: ReceiptRow[], over: Partial<DashboardSnapshot> = {}): DashboardSnapshot {
  const counts = { accepted: 0, ignored: 0, rejected: 0 }
  for (const r of receipts) counts[r.outcome] += 1
  return { health: healthy, receipts, counts, day_start: '2026-12-13T18:30:00Z', row_limit: 50, ...over }
}

// ---- Market Data and instruments (brief ALG-5 part 5b): Mon 14 Dec 2026 (IST is UTC + 5:30), with the made-up
// numbers of the approved previews.

/** Market Data before set-up; any field can be overridden. */
export function marketData(over: Partial<MarketDataStatus> = {}): MarketDataStatus {
  return {
    provider: null,
    server: null,
    key_store: { kind: 'system', problem: null },
    keys_stored: false,
    connection: { state: 'not_set_up' },
    session: null,
    stream: { state: 'off' },
    list: { state: 'waiting', from: null, last_list_day: null },
    subscriptions: { in_use: 0, today: 0, busiest: 0, limit: null },
    requests: null,
    picks: [],
    next_login_at: null,
    prices: { state: 'not_streaming' },
    down_turns_red_at: null,
    light: { level: 'off', text: 'Market Data: not set up', code: 'not_set_up' },
    revision: 1,
    ...over,
  }
}

/** A picked instrument, ready, streaming 173 subscriptions today. */
export const pick = (exchange: PickView['exchange'], name: string, over: Partial<PickView> = {}): PickView => ({
  exchange,
  name,
  picked_at: '2026-12-11T10:32:00Z',
  readiness: { state: 'ready' },
  need: { today: 173, normal: 87, normal_strikes: 43, busiest: 173 },
  streaming: 173,
  ...over,
})

/** Logged in at 08:25:03 IST, stream up, today's list in use (downloaded 08:30:07), NIFTY and SENSEX picked. */
export function connected(over: Partial<MarketDataStatus> = {}): MarketDataStatus {
  return marketData({
    provider: 'xts',
    server: 'https://md.example-broker.in',
    keys_stored: true,
    connection: { state: 'connected', since: '2026-12-14T02:55:03Z' },
    session: { logged_in_at: '2026-12-14T02:55:03Z', valid_until: '2026-12-15T02:55:03Z', access_ends: '2027-06-30', access_ends_soon: false },
    stream: { state: 'connected', since: '2026-12-14T02:55:04Z' },
    list: {
      state: 'in_use',
      trading_day: '2026-12-14',
      downloaded_at: '2026-12-14T03:00:07Z',
      instruments: 212,
      contracts: 84213,
      contracts_nse: 79102,
      contracts_bse: 5111,
      skipped_rows: 0,
      changes: 1,
      previous_day: '2026-12-11',
      file_name: '2026-12-14_xts.txt.gz',
      file_bytes: 3_240_000,
    },
    subscriptions: { in_use: 308, today: 308, busiest: 442, limit: 1000 },
    picks: [pick('NSE', 'NIFTY'), pick('BSE', 'SENSEX')],
    next_login_at: '2026-12-15T02:55:00Z',
    prices: { state: 'fresh' },
    light: { level: 'ok', text: 'Market Data: connected, prices fresh, today’s list in use', code: 'ok' },
    ...over,
  })
}

/** A row of the Instruments table: an NSE index, not picked; any field can be overridden. */
export function instrumentRow(name: string, over: Partial<InstrumentRow> = {}): InstrumentRow {
  return {
    exchange: 'NSE',
    name,
    kind: 'index',
    spot: '24238.65',
    lot_size: 65,
    lot_size_later: null,
    freeze_quantity: 1801,
    strike_gap: '50.00',
    nearest_expiry: '2026-12-29',
    nearest_expiry_closed: false,
    picked: false,
    status: { state: 'not_picked' },
    ...over,
  }
}

/** The Instruments view of the approved preview's "NIFTY picked" state. */
export function instrumentsView(over: Partial<InstrumentsView> = {}): InstrumentsView {
  return {
    list: { trading_day: '2026-12-14', downloaded_at: '2026-12-14T03:00:07Z', instruments: 212, instruments_nse: 206, instruments_bse: 6 },
    last_list_day: '2026-12-14',
    connected: true,
    subscriptions: { in_use: 308, today: 308, busiest: 442, limit: 1000 },
    rows: [
      instrumentRow('NIFTY', { nearest_expiry: '2026-12-15', picked: true, status: { state: 'picked', readiness: { state: 'ready' } } }),
      instrumentRow('SENSEX', {
        exchange: 'BSE',
        spot: '79912.40',
        lot_size: 20,
        freeze_quantity: 1001,
        strike_gap: '100',
        nearest_expiry: '2026-12-17',
        picked: true,
        status: { state: 'picked', readiness: { state: 'ready' } },
      }),
      instrumentRow('BANKNIFTY', { spot: '52861.30', lot_size: 30, freeze_quantity: 901, strike_gap: '100' }),
      instrumentRow('RELIANCE', { kind: 'stock', spot: '1412.30', lot_size: 500, freeze_quantity: 20001, strike_gap: '10' }),
    ],
    changes: {
      previous_day: '2026-12-11',
      rows: [{ exchange: 'NSE', name: 'FINNIFTY', change: 'freeze_quantity', from_expiry: null, before: '1801', after: '1561', expiries: [], picked: false }],
    },
    calendar: {
      today: '2026-12-14',
      today_kind: 'trading',
      today_holiday: null,
      next_trading_day: '2026-12-15',
      expiring_next_trading_day: ['NIFTY'],
      next_holiday: { date: '2026-12-25', name: 'Christmas' },
      years: [
        {
          year: 2026,
          holidays: [
            { date: '2026-01-15', name: 'Municipal Corporation Elections in Maharashtra' },
            { date: '2026-01-26', name: 'Republic Day' },
            { date: '2026-11-24', name: 'Prakash Gurpurb Sri Guru Nanak Dev' },
            { date: '2026-12-25', name: 'Christmas' },
          ],
          sources: ['NSE circular 212/2025 (NSE/FAOP/71777) of 12 Dec 2025', 'BSE notice of 12 Dec 2025'],
          approved_on: '2026-12-14',
          decision: '0027',
        },
      ],
      warnings: [{ kind: 'year_missing', year: 2027 }],
    },
    ...over,
  }
}

/** An expiry of the details panel: a weekly expiry with NIFTY's numbers; any field can be overridden. */
export function expiry(day: string, over: Partial<ExpiryRow> = {}): ExpiryRow {
  return { expiry: day, kind: 'weekly', lot_size: 65, freeze_quantity: 1801, strikes: 96, role: null, closed: null, holiday_name: null, lot_size_differs: false, ...over }
}

/** NIFTY's details on Mon 14 Dec 2026, the trading day before its 15 Dec expiry, picked. */
export function niftyDetails(over: Partial<InstrumentDetails> = {}): InstrumentDetails {
  return {
    exchange: 'NSE',
    name: 'NIFTY',
    kind: 'index',
    spot: { value: '24238.65', name: 'NIFTY 50', exchange: 'NSE' },
    lot_size: 65,
    lot_size_change: null,
    freeze_quantity: 1801,
    largest_order: { lots: 27, units: 1755 },
    strike_gap: '50',
    tick_size: '0.05',
    expiry_kinds: 'weekly and monthly',
    expiries: [
      expiry('2026-12-15', { role: 'expiring_next_trading_day' }),
      expiry('2026-12-22', { role: 'new_trades' }),
      expiry('2026-12-29', { kind: 'monthly' }),
      expiry('2027-01-05'),
      expiry('2027-01-12'),
      expiry('2027-01-19'),
      expiry('2027-01-25', { kind: 'monthly' }),
      expiry('2027-02-23', { kind: 'monthly', lot_size: 75, lot_size_differs: true }),
    ],
    problems: [],
    pick: pick('NSE', 'NIFTY'),
    picking: null,
    ...over,
  }
}

// ---- Live prices (brief ALG-5 part 5c): Mon 14 Dec 2026, 11:24:31 IST, the approved preview's made-up prices.

/** A spot row: NIFTY 50 at 24,238.65 (+101.40 from 24,137.25), fresh; any field can be overridden. */
export function spotRow(name = 'NIFTY 50', over: Partial<SpotRow> = {}): SpotRow {
  return {
    name,
    exchange: 'NSE',
    kind: 'index',
    header: true,
    picked_for: ['NIFTY'],
    price: '24238.65',
    close: '24137.25',
    change: '101.40',
    change_percent: '0.42',
    updated_at: '2026-12-14T05:54:31Z',
    state: { state: 'fresh' },
    ...over,
  }
}

/** The plan's example table around ATM 24250 (CE, PE), the rest made up; 24450's put last traded at 11:23:12. */
const NEAR: Record<number, [string, string]> = {
  24050: ['309.40', '104.15'],
  24100: ['276.85', '121.30'],
  24150: ['245.10', '140.20'],
  24200: ['215.80', '159.50'],
  24250: ['189.60', '176.35'],
  24300: ['164.90', '201.70'],
  24350: ['141.20', '227.95'],
  24400: ['119.80', '256.45'],
  24450: ['100.35', '286.90'],
}

/** The rows of NIFTY's 22 Dec expiry: 23200 to 25300 every 50 (43 strikes), 24250 chosen. */
export function strikeRows(): StrikeRowView[] {
  const rows: StrikeRowView[] = []
  for (let k = 23200; k <= 25300; k += 50) {
    const [ce, pe] = NEAR[k] ?? [String(Math.max(1, 24300 - k)) + '.00', String(Math.max(1, k - 24200)) + '.00']
    const outside = k < 23300 || k > 25200
    const putOld = k === 24450
    const difference = (Math.abs(Math.round(Number(ce) * 100) - Math.round(Number(pe) * 100)) / 100).toFixed(2)
    rows.push({
      strike: String(k),
      call: { price: ce, at: '2026-12-14T05:54:30Z' },
      put: { price: pe, at: putOld ? '2026-12-14T05:53:12Z' : '2026-12-14T05:54:31Z' },
      difference,
      verdict: k === 24250 ? 'chosen' : outside ? 'outside_window' : putOld ? 'put_too_old' : 'not_smallest',
    })
  }
  return rows
}

/** NIFTY's expiry for new trades today (Tue 22 Dec 2026); any field can be overridden. */
export function expiryWindow(over: Partial<ExpiryWindow> = {}): ExpiryWindow {
  return {
    expiry: '2026-12-22',
    role: 'new_trades',
    chooses: true,
    atm: '24250',
    window_low: '23300',
    window_high: '25200',
    streaming_low: '23200',
    streaming_high: '25300',
    strikes: 43,
    options: 86,
    chosen: '24250',
    rows: strikeRows(),
    ...over,
  }
}

/** The price cards at 11:24:31 IST: NIFTY 50 and SENSEX fresh, NIFTY picked with its 22 Dec and 15 Dec expiries. */
export function pricesView(over: Partial<PricesView> = {}): PricesView {
  return {
    at: '2026-12-14T05:54:31Z',
    market_open: true,
    next_open: '2026-12-15T03:45:00Z',
    feed: {
      last_tick_at: '2026-12-14T05:54:31.482Z',
      updates_last_minute: 18412,
      spot_only: false,
      dropped: 0,
      clock: { state: 'within' },
      last_candle: { name: 'NIFTY 50', minute: '2026-12-14T05:53:00Z' },
    },
    spots: [
      spotRow(),
      spotRow('SENSEX', { exchange: 'BSE', picked_for: [], price: '79912.40', close: '79610.25', change: '302.15', change_percent: '0.38' }),
    ],
    windows: [
      {
        exchange: 'NSE',
        name: 'NIFTY',
        spot_name: 'NIFTY 50',
        spot: '24238.65',
        spot_state: { state: 'fresh' },
        // by date, as the engine sends them
        expiries: [expiryWindow({ expiry: '2026-12-15', role: 'expiring_next_trading_day', chooses: false, chosen: null }), expiryWindow()],
      },
    ],
    ...over,
  }
}

/** A Check now report at 11:24:33 IST: six pass, the 2027 holiday file missing. */
export function checkReport(over: Partial<CheckReport> = {}): CheckReport {
  return {
    checked_at: '2026-12-14T05:54:33Z',
    took_ms: 84,
    trace_id: '7f3c9a1e04b24d6c',
    checks: [
      { code: 'session', title: 'Session', state: 'pass', detail: 'Valid until **Tue 15 Dec, 08:25 IST**. The server answered in 84 ms.' },
      { code: 'stream', title: 'Stream', state: 'pass', detail: 'Connected since 10:02:12 IST.' },
      { code: 'subscriptions', title: 'Subscriptions', state: 'pass', detail: '308 in use, up to 442 of 1,000 on the busiest day.' },
      { code: 'last_tick', title: 'Last tick', state: 'pass', detail: '0.4 s ago (11:24:32.981 IST). Every picked spot updated in the last 60 s.' },
      { code: 'list', title: 'Today’s list', state: 'pass', detail: 'In use: 84,213 contracts, downloaded at 08:30:07 IST.' },
      { code: 'calendar', title: 'Trading calendar', state: 'warning', detail: 'Today is a trading day. The **2027 holiday file is missing**: it is needed before Fri 1 Jan 2027.' },
      { code: 'clock', title: 'PC clock', state: 'pass', detail: 'Within 1 s of the exchange.' },
    ],
    ...over,
  }
}

/** A client account, logged in this morning (Tue 15 Dec 08:52:14 IST); any field can be overridden. */
export function accountView(over: Partial<AccountView> = {}): AccountView {
  return {
    account_id: '0b6c7d1e-2f3a-4b5c-8d9e-0f1a2b3c4d5e',
    name: 'CLIENT-04',
    provider: 'xts',
    server: 'https://xts.examplebroker.in',
    api_version: 'interactive_1.0.1',
    login_method: 'broker_page',
    log_in_by_itself: true,
    return_url: 'https://broker-login.invalid/return',
    client_code: 'DEMO412',
    key_kind: 'investor',
    state: { state: 'logged_in' },
    logged_in_at: '2026-12-15T03:22:14Z',
    logged_in_by_app: false,
    app_login: null,
    last_login_day: '2026-12-15',
    segments: ['NSE cash', 'NSE F&O', 'BSE cash', 'BSE F&O'],
    cannot_trade: [],
    check_failed: null,
    algo: { choice: 'set', id: '21001', category: '211' },
    created_at: '2026-12-14T10:49:24Z',
    unlinked_at: null,
    ...over,
  }
}

/** The client accounts status: one account logged in, no login under way; any field can be overridden. */
export function accountsStatus(over: Partial<AccountsStatus> = {}): AccountsStatus {
  return {
    key_store: { kind: 'system', problem: null },
    accounts: [accountView()],
    login: null,
    last_login: null,
    next_trading_day: '2026-12-16',
    light: { level: 'ok', text: 'Broker: CLIENT-04 logged in today at 08:52:14 IST', code: 'logged_in' },
    revision: 1,
    ...over,
  }
}

/** NIFTY 22 Dec 2026 options from the day's list (lot 65). */
export const niftyOption = (strike: string, option: 'CE' | 'PE'): ContractView => ({
  instrument: 'NIFTY',
  exchange: 'NSE',
  expiry: '2026-12-22',
  strike,
  option,
  lot_size: 65,
})

/** The broker's balance at 11:24:25 IST on Tue 15 Dec: ₹5,74,999.50 available. */
export function marginView(over: Partial<MarginView> = {}): MarginView {
  return {
    read_at: '2026-12-15T05:54:25Z',
    available: '574999.50',
    cash_available: '500000.00',
    collateral: '200000.00',
    margin_used: '125000.50',
    mtm: '848.25',
    ...over,
  }
}

/** An order of the broker's order book; defaults to a filled market buy of one lot, not placed by the app. */
export function orderRow(over: Partial<OrderRow> = {}): OrderRow {
  return {
    order_id: '1210483327',
    placed_at: '2026-12-15T04:42:44Z',
    contract: niftyOption('24300.00', 'CE'),
    segment: 'NSEFO',
    instrument_id: 35021,
    side: 'buy',
    order_type: 'Market',
    price: null,
    stop_price: null,
    quantity: 65,
    filled_quantity: 65,
    average_price: '164.90',
    status: 'Filled',
    reason: '',
    from_app: false,
    run_number: null,
    run_tag: null,
    ...over,
  }
}

/** A net position at the broker; defaults to one lot of the 24300 CE bought at 164.90. */
export function positionRow(over: Partial<PositionRow> = {}): PositionRow {
  return {
    contract: niftyOption('24300.00', 'CE'),
    symbol: 'NIFTY26DEC24300CE',
    segment: 'NSEFO',
    instrument_id: 35021,
    product: 'NRML',
    net_quantity: 65,
    buy_average: '164.90',
    sell_average: null,
    mtm: '419.25',
    from_app: false,
    ...over,
  }
}

/** The Interactive API view of CLIENT-04 at 11:24:31 IST: the preview's sample orders and positions, all fresh. */
export function brokerView(over: Partial<BrokerView> = {}): BrokerView {
  return {
    account_id: '0b6c7d1e-2f3a-4b5c-8d9e-0f1a2b3c4d5e',
    last_check: { at: '2026-12-15T05:54:14Z', result: 'valid' },
    margin: marginView(),
    last_margin: marginView(),
    orders: {
      read_at: '2026-12-15T05:54:30Z',
      rows: [
        orderRow({ order_id: '1210483328', placed_at: '2026-12-15T04:42:45Z', contract: niftyOption('24300.00', 'PE'), instrument_id: 35022, side: 'sell', average_price: '201.70' }),
        orderRow(),
        orderRow({
          order_id: '1210471190',
          placed_at: '2026-12-15T04:11:03Z',
          contract: niftyOption('24100.00', 'PE'),
          instrument_id: 35010,
          order_type: 'Limit',
          price: '118.00',
          quantity: 130,
          filled_quantity: 0,
          average_price: null,
          status: 'Cancelled',
          reason: 'Cancelled by user',
        }),
      ],
    },
    positions: {
      read_at: '2026-12-15T05:54:30Z',
      rows: [
        positionRow(),
        positionRow({
          contract: niftyOption('24300.00', 'PE'),
          symbol: 'NIFTY26DEC24300PE',
          instrument_id: 35022,
          net_quantity: -65,
          buy_average: null,
          sell_average: '201.70',
          mtm: '429.00',
        }),
      ],
      total_mtm: '848.25',
    },
    refresh_failed: null,
    reading: [],
    contracts_named: true,
    ...over,
  }
}

// ---- Strategies (brief ALG-7 part 7a): the approved preview's sample, Tue 15 Dec 2026 at 11:24 IST unless said ----

const uuid = (n: number) => `0190a4c2-7e1d-7000-8000-${String(n).padStart(12, '0')}`

/** The ADC TF preset's six script values (rule E2). */
export const ADC_VALUES: ValueView[] = [
  { name: 'Slow view candles', value: '30 minutes' },
  { name: 'Lead factor', value: '1.27' },
  { name: 'Slow average', value: '63 candles of HLC3' },
  { name: 'Fast view averages', value: '14, from 5 to 300 candles' },
  { name: 'Base average', value: '113 candles' },
  { name: 'Trend average', value: 'last 30 calendar days' },
]

/** The EMA Band preset's six script values. */
export const EMA_VALUES: ValueView[] = [
  { name: 'Band averages', value: '14 candles of highs and of lows' },
  { name: 'Signal line', value: '5 candles of closes' },
  { name: 'Trend candles', value: '30 minutes' },
  { name: 'Trend average', value: '100 candles' },
  { name: 'Lock switches on', value: 'at 2.5% profit' },
  { name: 'Lock keeps', value: '65% of the best profit' },
]

/** ADC TF's newest accepted NIFTY message: Long for the 11:23 candle at 11:24:01, as D-404. */
export function lastMessage(over: Partial<LastMessageView> = {}): LastMessageView {
  return {
    side: 'long',
    candle_time: '2026-12-15T05:53:00Z',
    received_at: '2026-12-15T05:54:01.214Z',
    script_version: '2026-12-14.1',
    decision_id: 404,
    from_this_pc: false,
    version_differs: false,
    ...over,
  }
}

/** ADC TF's NIFTY alert row: on time, 129 messages accepted today and 2 ignored as the same candle again. */
export function alertRowView(over: Partial<AlertRowView> = {}): AlertRowView {
  return {
    alert_row_id: uuid(101),
    exchange: 'NSE',
    instrument: 'NIFTY',
    name_in_messages: 'NIFTY',
    kind: 'index',
    listed: 'today',
    picked: true,
    added_at: '2026-12-14T11:03:12Z',
    last: lastMessage(),
    accepted_today: 129,
    not_followed_today: 2,
    not_followed: [
      { received_at: '2026-12-15T05:50:01Z', outcome: 'ignored', reason: 'duplicate', candle_time: '2026-12-15T05:49:00Z', decision_id: 400 },
      { received_at: '2026-12-15T04:37:03Z', outcome: 'ignored', reason: 'duplicate', candle_time: '2026-12-15T04:36:00Z', decision_id: 314 },
    ],
    light: { state: 'on_time' },
    ...over,
  }
}

/** A script copy of ADC TF, 2026-12-14.1, saved Mon 14 Dec at 16:35 IST. */
export function scriptCopyView(over: Partial<ScriptCopyView> = {}): ScriptCopyView {
  return { script_id: uuid(201), added_at: '2026-12-14T11:05:40Z', version: '2026-12-14.1', file_name: 'adc_tf.pine', bytes: 18_432, values: ADC_VALUES, ...over }
}

const history = (audit_id: number, at: string, event: string, what: string, detail: string): StrategyHistoryRow => ({ audit_id, at, event, what, detail })

/** ADC TF, added from its preset on Mon 14 Dec at 16:31 IST, with its NIFTY alert and one script copy. */
export function strategyView(over: Partial<StrategyView> = {}): StrategyView {
  return {
    strategy_id: uuid(1),
    name: 'ADC TF',
    preset: 'adc_tf',
    candle_minutes: 1,
    messages_per_day: 375,
    last_candle: '15:29',
    last_candle_minutes: 1,
    sides: ['long', 'short', 'flat'],
    alert_after_secs: 90,
    square_off_after_secs: 300,
    development: false,
    added_at: '2026-12-14T11:01:05Z',
    retired_at: null,
    secret: { state: 'kept' },
    rows: [alertRowView()],
    not_mapped: [],
    copies: [scriptCopyView()],
    message_version: { version: '2026-12-14.1', since: '2026-12-15T03:46:01Z', matches_newest_copy: true },
    history: [
      history(14, '2026-12-14T11:05:40Z', 'strategy_script.added', 'Script copy added', '2026-12-14.1, 6 values'),
      history(13, '2026-12-14T11:03:12Z', 'strategy_alert.added', 'Alert added', 'NIFTY (NSE), name in messages NIFTY'),
      history(12, '2026-12-14T11:01:05Z', 'strategy.secret_made', 'Secret code made', 'kept in this computer’s key store'),
      history(11, '2026-12-14T11:01:05Z', 'strategy.added', 'Strategy added', 'from the ADC TF preset: 1-minute candles; Long, Short, Flat; 1 min 30 s and 5 min'),
    ],
    ...over,
  }
}

/** EMA Band: 10-minute candles, NIFTY and BANKNIFTY, both on time. */
export function emaBandView(over: Partial<StrategyView> = {}): StrategyView {
  return strategyView({
    strategy_id: uuid(2),
    name: 'EMA Band',
    preset: 'ema_band',
    candle_minutes: 10,
    messages_per_day: 38,
    last_candle: '15:25',
    last_candle_minutes: 5,
    alert_after_secs: 660,
    square_off_after_secs: 1800,
    added_at: '2026-12-14T11:11:02Z',
    rows: [
      alertRowView({
        alert_row_id: uuid(102),
        added_at: '2026-12-14T11:12:30Z',
        last: lastMessage({ candle_time: '2026-12-15T05:35:00Z', received_at: '2026-12-15T05:45:02Z', decision_id: 389 }),
        accepted_today: 12,
        not_followed_today: 0,
        not_followed: [],
      }),
      alertRowView({
        alert_row_id: uuid(103),
        instrument: 'BANKNIFTY',
        name_in_messages: 'BANKNIFTY',
        added_at: '2026-12-14T11:12:51Z',
        last: lastMessage({ side: 'flat', candle_time: '2026-12-15T05:35:00Z', received_at: '2026-12-15T05:45:03Z', decision_id: 390 }),
        accepted_today: 11,
        not_followed_today: 1,
        not_followed: [{ received_at: '2026-12-15T05:26:20Z', outcome: 'ignored', reason: 'late', candle_time: '2026-12-15T05:05:00Z', decision_id: null }],
      }),
    ],
    copies: [scriptCopyView({ script_id: uuid(202), added_at: '2026-12-14T11:14:18Z', file_name: 'ema_band.pine', bytes: 9_216, values: EMA_VALUES })],
    history: [history(21, '2026-12-14T11:11:02Z', 'strategy.added', 'Strategy added', 'from the EMA Band preset: 10-minute candles; Long, Short, Flat; 11 min and 30 min')],
    ...over,
  })
}

/** TREND 15: retired Mon 14 Dec at 16:58 IST, Long and Flat only, one NIFTY alert, no script copy. */
export function trendView(over: Partial<StrategyView> = {}): StrategyView {
  return strategyView({
    strategy_id: uuid(3),
    name: 'TREND 15',
    preset: 'other',
    candle_minutes: 15,
    messages_per_day: 25,
    last_candle: '15:15',
    last_candle_minutes: 15,
    sides: ['long', 'flat'],
    alert_after_secs: 1200,
    square_off_after_secs: 2700,
    added_at: '2026-12-14T11:20:31Z',
    retired_at: '2026-12-14T11:28:44Z',
    rows: [alertRowView({ alert_row_id: uuid(104), added_at: '2026-12-14T11:22:10Z', last: null, accepted_today: 0, not_followed_today: 0, not_followed: [], light: { state: 'retired' } })],
    copies: [],
    message_version: null,
    history: [
      history(34, '2026-12-14T11:28:44Z', 'strategy.retired', 'Retired', 'its messages are rejected from now on'),
      history(31, '2026-12-14T11:20:31Z', 'strategy.added', 'Strategy added', 'Other: 15-minute candles; Long and Flat; 20 min and 45 min'),
    ],
    ...over,
  })
}

/** DEMO: made at start-up from the development settings; its messages come from "just send-alert". */
export function demoView(over: Partial<StrategyView> = {}): StrategyView {
  return strategyView({
    strategy_id: uuid(4),
    name: 'DEMO',
    preset: 'other',
    development: true,
    added_at: '2026-12-15T03:10:12Z',
    secret: { state: 'development' },
    rows: [
      alertRowView({
        alert_row_id: uuid(105),
        added_at: '2026-12-15T03:10:12Z',
        last: lastMessage({ side: 'short', received_at: '2026-12-15T05:54:00Z', script_version: null, decision_id: 403, from_this_pc: true }),
        accepted_today: 7,
        not_followed_today: 2,
        not_followed: [
          { received_at: '2026-12-15T05:40:00Z', outcome: 'rejected', reason: 'wrong_secret', candle_time: '2026-12-15T05:39:00Z', decision_id: null },
          { received_at: '2026-12-15T05:30:00Z', outcome: 'ignored', reason: 'duplicate', candle_time: '2026-12-15T05:29:00Z', decision_id: 371 },
        ],
      }),
    ],
    copies: [],
    message_version: null,
    history: [history(41, '2026-12-15T03:10:12Z', 'strategy.added', 'Made at start-up', 'from the development settings (APP_DEMO_SECRET)')],
    ...over,
  })
}

/** Add strategy's three presets (rule A5). */
export const PRESETS: PresetView[] = [
  { preset: 'adc_tf', label: 'ADC TF', name: 'ADC TF', candle_minutes: 1, sides: ['long', 'short', 'flat'], alert_after_secs: 90, square_off_after_secs: 300, values: ADC_VALUES },
  { preset: 'ema_band', label: 'EMA Band', name: 'EMA Band', candle_minutes: 10, sides: ['long', 'short', 'flat'], alert_after_secs: 660, square_off_after_secs: 1800, values: EMA_VALUES },
  { preset: 'other', label: 'Other', name: '', candle_minutes: null, sides: ['long', 'short', 'flat'], alert_after_secs: null, square_off_after_secs: null, values: [] },
]

/** The Strategies screen on Tue 15 Dec 2026 at 11:24:31 IST: ADC TF, EMA Band and the retired TREND 15. */
export function strategiesView(over: Partial<StrategiesView> = {}): StrategiesView {
  return {
    as_of: '2026-12-15T05:54:31Z',
    strategies: [strategyView(), emaBandView(), trendView()],
    presets: PRESETS,
    key_store: 'system',
    receiver: '127.0.0.1:8442/hooks/tradingview',
    market_open: true,
    next_open: '2026-12-16T03:45:00Z',
    ...over,
  }
}

/** An instrument Add alert offers. */
export function instrumentOption(over: Partial<InstrumentOption> = {}): InstrumentOption {
  return { exchange: 'NSE', name: 'NIFTY', kind: 'index', picked: true, name_in_messages: 'NIFTY', ...over }
}

/** Today's list as Add alert offers it: three indices and two stocks. */
export function instrumentOptions(over: Partial<InstrumentOptions> = {}): InstrumentOptions {
  return {
    list_day: '2026-12-15',
    is_today: true,
    instruments: [
      instrumentOption(),
      instrumentOption({ name: 'BANKNIFTY', name_in_messages: 'BANKNIFTY' }),
      instrumentOption({ name: 'FINNIFTY', name_in_messages: 'FINNIFTY', picked: false }),
      instrumentOption({ exchange: 'BSE', name: 'SENSEX', name_in_messages: 'SENSEX' }),
      instrumentOption({ name: 'RELIANCE', kind: 'stock', picked: false, name_in_messages: 'RELIANCE' }),
    ],
    ...over,
  }
}

// ---- The alert address and the Received tab (brief ALG-7 part 7b): the preview's sample, alerts.yourdomain.example on
// port 8443, its certificate got on Mon 14 Dec 2026 at 16:12 IST, at Tue 15 Dec 2026 11:24 IST.

export const TRADINGVIEW_SENDERS = ['52.89.214.238', '34.212.75.30', '54.218.53.128', '52.32.178.7']

export function certificateBrief(over: Partial<CertificateBrief> = {}): CertificateBrief {
  return {
    domain: 'alerts.yourdomain.example',
    issuer: 'Let’s Encrypt',
    not_before: '2026-12-14T10:42:00Z',
    not_after: '2027-03-14T10:42:00Z',
    length_days: 90,
    days_left: 88,
    renew_from: '2027-02-12T10:42:00Z',
    window: null,
    got_at: '2026-12-14T10:42:05Z',
    ...over,
  }
}

/** The alert address working: the certificate in place, ADC TF's NIFTY message at 11:24:01 IST answered in 3 ms. */
export function addressStatus(over: Partial<AlertAddressStatus> = {}): AlertAddressStatus {
  return {
    state: { state: 'working' },
    light: { level: 'ok', code: 'working', text: 'TradingView: alerts arrive at alerts.yourdomain.example; last message 11:24:01 IST' },
    domain: 'alerts.yourdomain.example',
    port: 8443,
    address: 'https://alerts.yourdomain.example/hooks/tradingview',
    local_receiver: '127.0.0.1:8442',
    getting: null,
    certificate: certificateBrief(),
    renewal: null,
    last_message: { at: '2026-12-15T05:54:01.087Z', strategy: 'ADC TF', instrument: 'NIFTY', handled_us: 3000 },
    quiet: [],
    latest: null,
    ...over,
  }
}

/** Before anything is saved (all of part 7a): alerts reach the app only from this PC. */
export const notSetStatus = (over: Partial<AlertAddressStatus> = {}): AlertAddressStatus =>
  addressStatus({
    state: { state: 'not_set' },
    light: { level: 'off', code: 'this_pc_only', text: 'TradingView: listening on this PC only (127.0.0.1:8442)' },
    domain: null,
    port: null,
    address: null,
    certificate: null,
    last_message: null,
    ...over,
  })

/** The Setup tab of the working address, on Tue 15 Dec 2026 at 11:24 IST with the market open. */
export function addressView(over: Partial<AlertAddressView> = {}): AlertAddressView {
  const last = ['2026-12-15T05:54:01Z', '2026-12-15T05:50:01Z', '2026-12-15T05:53:01Z', '2026-12-15T05:48:01Z']
  return {
    status: addressStatus(),
    local_port: 8442,
    suggested_port: 8443,
    dns: { state: 'points_to', addresses: ['203.0.113.24'], checked_at: '2026-12-15T05:50:00Z' },
    lan_address: '192.168.1.20',
    listening_since: '2026-12-15T03:10:15Z',
    proved_at: '2026-12-14T10:42:00Z',
    failed_checks: 0,
    checks_free_at: null,
    agreed: { at: '2026-12-14T10:41:00Z', terms_url: 'https://letsencrypt.org/documents/LE-SA-v1.6-August-18-2025.pdf' },
    terms_url: 'https://letsencrypt.org/documents/LE-SA-v1.6-August-18-2025.pdf',
    senders: TRADINGVIEW_SENDERS.map((address, i) => ({ address, tradingview: true, last_message: last[i]! })),
    senders_are_tradingview: true,
    tradingview_senders: TRADINGVIEW_SENDERS,
    max_senders: 16,
    dropped_today: { total: 41, addresses: 7 },
    first_message: { at: '2026-12-15T03:46:01Z', strategy: 'ADC TF', instrument: 'NIFTY', handled_us: 2000 },
    market_open: true,
    next_open: '2026-12-16T03:45:00Z',
    key_store: 'system',
    ...over,
  }
}

/** Mon 14 Dec 2026 after the close: nothing saved yet, no Let's Encrypt account. */
export const notSetView = (over: Partial<AlertAddressView> = {}): AlertAddressView =>
  addressView({
    status: notSetStatus(),
    dns: null,
    listening_since: null,
    proved_at: null,
    agreed: null,
    senders: TRADINGVIEW_SENDERS.map((address) => ({ address, tradingview: true, last_message: null })),
    dropped_today: { total: 0, addresses: 0 },
    first_message: null,
    market_open: false,
    next_open: '2026-12-15T03:45:00Z',
    ...over,
  })

/** Domain and port saved at 16:10:30 IST; the certificate not asked for yet. */
export const readyView = (over: Partial<AlertAddressView> = {}): AlertAddressView =>
  notSetView({
    status: addressStatus({
      state: { state: 'ready' },
      light: { level: 'off', code: 'this_pc_only', text: 'TradingView: listening on this PC only (127.0.0.1:8442)' },
      certificate: null,
      last_message: null,
    }),
    dns: { state: 'points_to', addresses: ['203.0.113.24'], checked_at: '2026-12-14T10:40:31Z' },
    listening_since: '2026-12-14T10:40:30Z',
    ...over,
  })

/** One message to the receiver. */
export function receivedRow(over: Partial<ReceivedRow> = {}): ReceivedRow {
  return {
    ...accepted({
      received_at: '2026-12-15T05:54:01.087Z',
      strategy: 'ADC TF',
      instrument: 'NIFTY',
      side: 'long',
      candle_time: '2026-12-15T05:53:00Z',
      decision_id: 404,
      handled_us: 3000,
      decision: noAction({ decided_at: '2026-12-15T05:54:01.090Z' }),
    }),
    from: '52.89.214.238',
    sender: 'trading_view',
    candle_end: '2026-12-15T05:54:00Z',
    ...over,
  }
}

/** A page of today's messages; the counts are these rows'. */
export function receivedPage(rows: ReceivedRow[], over: Partial<ReceivedPage> = {}): ReceivedPage {
  const counts = { all: rows.length, traded: 0, no_action: 0, ignored: 0, rejected: 0 }
  for (const r of rows) {
    if (r.outcome === 'accepted') counts.no_action += 1
    else counts[r.outcome] += 1
  }
  return { rows, counts, first_at: rows[rows.length - 1]?.received_at ?? null, ever: rows.length > 0, day_start: '2026-12-14T18:30:00Z', more: false, ...over }
}

/** One message in full: the newest copy's version, every check passed. */
export function receivedDetail(over: Partial<ReceivedDetail> = {}): ReceivedDetail {
  return {
    ...receivedRow(),
    http_status: 200,
    // as the engine stores it: compact, keys in order, the secret code's value replaced (rule C5)
    body: '{"candle_time":"2026-12-15T11:23:00+05:30","instrument":"NIFTY","previous_side":"Short","script_version":"2026-12-14.1","secret":"[redacted]","side":"Long","side_since":"2026-12-15T09:42:00+05:30","side_since_price":"24180.55","strategy":"ADC TF"}',
    message: {
      previous_side: 'short',
      side_since: '2026-12-15T04:12:00Z',
      side_since_price: '24180.5500',
      script_version: '2026-12-14.1',
      version: { state: 'newest_copy' },
    },
    checks: [
      { passed: true, text: 'From an allowed sender (TradingView)' },
      { passed: true, text: 'Every field present and valid' },
      { passed: true, text: 'ADC TF, active; right secret code; Long is a side it sends' },
      { passed: true, text: 'NIFTY has an alert on ADC TF' },
      { passed: true, text: 'On ADC TF’s candles; finished at 11:24:00; came 1.1 s later' },
      { passed: true, text: 'A new candle (the newest before it was 11:22, D-403)' },
    ],
    ...over,
  }
}
