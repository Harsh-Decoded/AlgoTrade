// Test data builders for the engine's rows (standard 13.8). Fake values only.
import type {
  DashboardSnapshot,
  DecisionSummary,
  ExpiryRow,
  Health,
  InstrumentDetails,
  InstrumentRow,
  InstrumentsView,
  MarketDataStatus,
  PickView,
  ReceiptRow,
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
    light: { level: 'off', text: 'Market Data: not set up' },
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
    light: { level: 'ok', text: "Market Data: connected, today's list in use" },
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
