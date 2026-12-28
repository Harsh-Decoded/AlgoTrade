// Made-up strategy runs for the screen tests (the approved previews' sample story: Tue 15 Dec 2026, a NIFTY expiry
// day). No real client, account or price.
import type { EventView, LedgerCard, LiveOrdersView, PositionLine, RunCard, RunsPublished } from '@/lib/engine/types'

export const TODAY = '2026-12-15'
/** Tue 15 Dec 2026 11:24:31 IST. */
export const NOW = Date.parse('2026-12-15T05:54:31Z')

export const leg = (over: Partial<PositionLine> = {}): PositionLine => ({
  kind: 'call_leg',
  contract: 'NIFTY 15 Dec 24250 CE',
  instrument_id: 41001,
  expiry: '2026-12-15',
  strike: '24250',
  option: 'CE',
  side: 'bought',
  lots: 77,
  units: 5005,
  average_price: '131.10',
  last_price: '71.45',
  seen_price: null,
  seen_at: null,
  pnl: '-298548.25',
  trade: 4,
  waiting: false,
  missing: false,
  broker_units: null,
  ...over,
})

/** NIFTY ADC TF #1 holding Long, on time. */
export const runCard = (over: Partial<RunCard> = {}): RunCard => ({
  run_id: '0193f5a2-0000-7000-8000-000000000001',
  run_number: 1,
  label: 'NIFTY ADC TF #1',
  mode: 'paper',
  live_orders: null,
  broker_match: null,
  strategy_id: '0193f5a2-0000-7000-8000-0000000000a1',
  strategy_name: 'ADC TF',
  candle_minutes: 1,
  alert_row_id: '0193f5a2-0000-7000-8000-0000000000b1',
  exchange: 'NSE',
  instrument: 'NIFTY',
  account_id: '0193f5a2-0000-7000-8000-0000000000c4',
  account_name: 'CLIENT-04',
  lots: 77,
  lot_size: 65,
  units: 5005,
  settings: {
    max_loss: '500000',
    start_setting: 'enter_at_once',
    alert_after_secs: 90,
    square_off_after_secs: 300,
    hedge_on: true,
    hedge_distance: '3',
    hedge_buy_at: '15:15',
    hedge_sell_at: '09:16',
    roll_at: '13:30',
    live_orders: LIMIT_ORDERS,
  },
  started_at: '2026-12-07T04:28:00Z',
  stopped_at: null,
  status: 'following',
  status_reason: null,
  status_words: 'Following',
  state: 'long',
  state_words: 'Long',
  operation: null,
  attention: null,
  waiting: null,
  preparing: null,
  not_placed_at: null,
  roll_waits_for_message: false,
  hedge_buy_waits_for_message: false,
  modify_pending: false,
  light: { tone: 'ok', words: 'Following · holds Long', short: 'Long' },
  signal: {
    side: 'long',
    side_since: '2026-12-11T05:00:00Z',
    side_since_price: '24236.40',
    candle_time: '2026-12-15T05:53:00Z',
    received_at: '2026-12-15T05:54:01Z',
    decision_id: 5252,
    kept: false,
    watch: 'on_time',
    late_since: null,
    late_at: '2026-12-15T05:55:31Z',
    square_off_at: null,
  },
  money: {
    since_start: '214714.50',
    booked: '-71321.25',
    open: '286035.75',
    trade: '256005.75',
    has_trade: true,
    trade_number: 4,
    trade_direction: 'long',
    trade_entered_at: '2026-12-11T05:01:02Z',
    trade_entry_spot: '24238.20',
    points_since_entry: '74.20',
    today: '482732.25',
    max_loss: '500000',
    max_loss_used: '0',
    max_loss_percent: 0,
    unknown: false,
  },
  positions: [leg(), leg({ kind: 'put_leg', contract: 'NIFTY 15 Dec 24250 PE', option: 'PE', side: 'sold', average_price: '125.85', last_price: '9.05', pnl: '584584.00' })],
  positions_open: '286035.75',
  margin_blocked: '8658650.00',
  margin_not_known: false,
  decision_id: null,
  schedule: [
    { at: '2026-12-15T08:00:00Z', run_id: '0193f5a2-0000-7000-8000-000000000001', label: 'NIFTY ADC TF #1', kind: 'roll', what: 'Roll to 22 Dec: square off 15 Dec 24250, open Long in 22 Dec on a strike chosen again, 77 lots', waits: false },
    { at: '2026-12-15T09:45:00Z', run_id: '0193f5a2-0000-7000-8000-000000000001', label: 'NIFTY ADC TF #1', kind: 'hedge_buy', what: 'Buy hedge: PE about 3% below spot, 22 Dec, 77 lots', waits: false },
  ],
  ...over,
})

/** The live orders' defaults (brief ALG-9 PICK 115): Limit, 1% room, retried after 10 s once at the best price. */
export const LIMIT_ORDERS: LiveOrdersView = {
  order_type: 'limit',
  limit_room_percent: '1.0',
  retry_after_secs: 10,
  retries_at_best: 1,
  words: 'Limit 1% · not filled in 10 s: 1 try at the new best price, then 1 with 2% room',
}

/** NIFTY ADC TF #2: live since 09:58 with 1 lot, holding Long at the broker, matched at 11:24:00 (brief ALG-9). */
export const liveCard = (over: Partial<RunCard> = {}): RunCard => {
  const base = runCard()
  return runCard({
    run_id: '0193f5a2-0000-7000-8000-000000000003',
    run_number: 3,
    label: 'NIFTY ADC TF #2',
    mode: 'live',
    live_orders: LIMIT_ORDERS,
    broker_match: { outcome: 'matched', at: '2026-12-15T05:54:00Z', words: 'Matches the broker' },
    lots: 1,
    units: 65,
    started_at: '2026-12-15T04:28:00Z',
    settings: { ...base.settings, max_loss: '25000' },
    money: { ...base.money, since_start: '932.75', booked: '0', open: '932.75', trade: '932.75', trade_number: 1, today: '932.75', max_loss: '25000', max_loss_used: '0', max_loss_percent: 0 },
    positions: [
      leg({ contract: 'NIFTY 22 Dec 24300 CE', instrument_id: 35021, expiry: '2026-12-22', strike: '24300', lots: 1, units: 65, average_price: '164.90', last_price: '172.05', pnl: '464.75', trade: 1, broker_units: 65 }),
      leg({ kind: 'put_leg', contract: 'NIFTY 22 Dec 24300 PE', instrument_id: 35022, expiry: '2026-12-22', strike: '24300', option: 'PE', side: 'sold', lots: 1, units: 65, average_price: '148.20', last_price: '141.00', pnl: '468.00', trade: 1, broker_units: -65 }),
    ],
    positions_open: '932.75',
    margin_blocked: '113120.00',
    schedule: [],
    ...over,
  })
}

export const ledgerCard = (over: Partial<LedgerCard> = {}): LedgerCard => ({
  account_id: '0193f5a2-0000-7000-8000-0000000000c4',
  account_name: 'CLIENT-04',
  mode: 'paper',
  period: { number: 1, money: '20000000', started_at: '2026-12-07T04:11:00Z' },
  booked: '-142699.75',
  open: '179741.25',
  balance: '20037041.50',
  blocked: '13862170.00',
  available: '6174871.50',
  runs: 3,
  open_lines: 4,
  can_start_new_period: false,
  ...over,
})

export const published = (over: Partial<RunsPublished> = {}): RunsPublished => {
  const card = runCard()
  return {
    at: '2026-12-15T05:54:31Z',
    runs: [card],
    switch: { new_orders: 'allowed', hedge_buys_run: true, rolls_run: true, since: null },
    ledgers: [ledgerCard()],
    schedule: card.schedule,
    market_open: true,
    last_match: { at: '2026-12-15T05:54:00Z', kind: 'minute', matched: [card.run_id], not_matched: [] },
    live_switch: { on: false, since: null },
    broker_matches: [],
    ...over,
  }
}

export const eventLine = (over: Partial<EventView> = {}): EventView => ({
  at: '2026-12-15T05:54:01Z',
  first_at: null,
  decision_id: 5252,
  first_decision_id: null,
  trigger: 'message',
  event: 'run.no_action',
  reason: 'same_side',
  tone: 'note',
  words: 'Long: nothing to do',
  detail: 'holds Long: nothing to do',
  detail_tone: null,
  count: 1,
  ...over,
})
