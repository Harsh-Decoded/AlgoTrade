// Test data builders for the engine's rows (standard 13.8). Fake values only.
import type {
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
  InstrumentsView,
  MarketDataStatus,
  PickView,
  PricesView,
  ReceiptRow,
  SpotRow,
  StrikeRowView,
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

export const noAction = (over: Partial<DecisionSummary> = {}): DecisionSummary => ({
  action: 'no_action',
  reason: 'no_strategy_runs',
  decided_at: '2026-12-14T05:54:05.115Z',
  latency_us: 3100,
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
  receiver_address: '127.0.0.1:8443/hooks/tradingview',
  recheck_secs: 5,
}

export const databaseLost: Health = {
  database: { state: 'down', since: '2026-12-14T05:54:40Z', problem: 'connection refused' },
  receiver: 'refusing',
  receiver_address: '127.0.0.1:8443/hooks/tradingview',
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
    return_url: 'https://broker-login.invalid/return',
    client_code: 'DEMO412',
    key_kind: 'investor',
    state: { state: 'logged_in' },
    logged_in_at: '2026-12-15T03:22:14Z',
    last_login_day: '2026-12-15',
    segments: ['NSE cash', 'NSE F&O', 'BSE cash', 'BSE F&O'],
    cannot_trade: [],
    check_failed: null,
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
