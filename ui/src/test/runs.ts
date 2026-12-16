// Made-up strategy runs for the screen tests (the approved previews' sample story: Tue 15 Dec 2026, a NIFTY expiry
// day). No real client, account or price.
import type { EventView, LedgerCard, PositionLine, RunCard, RunsPublished } from '@/lib/engine/types'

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
  pnl: '-298548.25',
  waiting: false,
  ...over,
})

/** NIFTY ADC TF #1 holding Long, on time. */
export const runCard = (over: Partial<RunCard> = {}): RunCard => ({
  run_id: '0193f5a2-0000-7000-8000-000000000001',
  run_number: 1,
  label: 'NIFTY ADC TF #1',
  mode: 'paper',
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
  decision_id: null,
  schedule: [
    { at: '2026-12-15T08:00:00Z', run_id: '0193f5a2-0000-7000-8000-000000000001', label: 'NIFTY ADC TF #1', kind: 'roll', what: 'Roll to 22 Dec: square off 15 Dec 24250, open Long in 22 Dec on a strike chosen again, 77 lots', waits: false },
    { at: '2026-12-15T09:45:00Z', run_id: '0193f5a2-0000-7000-8000-000000000001', label: 'NIFTY ADC TF #1', kind: 'hedge_buy', what: 'Buy hedge: PE about 3% below spot, 22 Dec, 77 lots', waits: false },
  ],
  ...over,
})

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
  count: 1,
  ...over,
})
