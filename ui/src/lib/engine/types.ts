// The engine's contract with the window (Tauri commands and events), mirroring the Rust types field for field. JSON
// is snake_case everywhere, like the alert receiver's. Instants are RFC 3339 strings in UTC (read them with
// lib/format toMs); ids that also appear in the log are 32 hex digits.

export type TradingMode = 'paper'

export type DatabaseHealth = { state: 'up'; since: string; server: string } | { state: 'down'; since: string; problem: string }

export type ReceiverState = 'listening' | 'refusing'

export type Health = {
  database: DatabaseHealth
  receiver: ReceiverState
  /** such as "127.0.0.1:8443/hooks/tradingview" */
  receiver_address: string
  /** how often the engine checks the database (the banner's countdown) */
  recheck_secs: number
}

export type Outcome = 'accepted' | 'ignored' | 'rejected'

export type DecisionSummary = { action: string; reason: string; decided_at: string; latency_us: number }

/** One request to the alert receiver (decision 0023, pick 8). Claimed fields are as sent, cut to 64 characters. */
export type ReceiptRow = {
  receipt_id: string
  received_at: string
  outcome: Outcome
  /**
   * accepted; ignored: duplicate, older_candle, not_on_candles, candle_not_finished, late; rejected: unknown_strategy,
   * retired_strategy, wrong_secret, no_secret_code, side_not_sent, not_mapped, invalid_json, body_too_large,
   * missing_<field>, invalid_<field>
   */
  reason: string
  strategy: string | null
  instrument: string | null
  side: string | null
  candle_time: string | null
  /** accepted: this alert's decision id; ignored: the decision id of the alert it repeats or follows */
  decision_id: number | null
  handled_us: number
  decision: DecisionSummary | null
}

export type Counts = Record<Outcome, number>

export type DashboardSnapshot = {
  health: Health
  /** today's receipts (IST day), newest first, at most row_limit */
  receipts: ReceiptRow[]
  counts: Counts
  /** midnight IST of the day shown */
  day_start: string
  row_limit: number
}

export type EngineEvent =
  | { kind: 'receipt'; row: ReceiptRow }
  | { kind: 'decision'; decision_id: number; decision: DecisionSummary }
  | { kind: 'health'; health: Health }
  | { kind: 'alert_refused'; received_at: string; trace_id: string }
  | { kind: 'market_data'; status: MarketDataStatus }
  | { kind: 'market_data_log'; row: LogRow }
  | { kind: 'instruments' }
  | { kind: 'accounts'; status: AccountsStatus }
  | { kind: 'accounts_log'; row: SessionLogRow }
  | { kind: 'notice'; level: 'warning' | 'error'; title: string; text: string; at: string; link: NoticeLink | null }
  | { kind: 'strategies' }
  | BrokerReadEvent

/** An in-app alert's button: its words and the app page it opens ("/strategies?strategy=…&add_alert=NIFTY"). */
export type NoticeLink = { label: string; href: string }

// ---- Market Data and instruments (brief ALG-5 part 5b). Dates are "2026-12-14" (IST calendar days); prices and
// strike gaps are decimal strings such as "24238.65", never binary floats (standard 5.14).

/** A calendar day, "2026-12-14". */
export type Day = string
/** A decimal number as text, "24238.65". */
export type DecimalText = string

export type Connection =
  | { state: 'not_set_up' }
  | { state: 'no_key_store'; problem: string }
  | { state: 'waiting'; next_login_at: string }
  | { state: 'logging_in'; since: string }
  | { state: 'connected'; since: string }
  | { state: 'retrying'; since: string; reason: string; next_try_at: string }
  | { state: 'login_refused'; at: string; reason: string; trace_id: string }
  | { state: 'key_in_use_elsewhere'; since: string; reason: string }
  | { state: 'disconnected'; at: string }

export type SessionView = { logged_in_at: string; valid_until: string; access_ends: Day | null; access_ends_soon: boolean }

export type StreamView =
  | { state: 'off' }
  | { state: 'connecting'; since: string }
  | { state: 'connected'; since: string }
  | { state: 'reconnecting'; since: string; reason: string; tries: number; next_try_at: string }

export type ListView =
  | { state: 'not_needed'; last_list_day: Day | null }
  | { state: 'waiting'; from: string | null; last_list_day: Day | null }
  | { state: 'downloading'; since: string; tries: number }
  | {
      state: 'in_use'
      trading_day: Day
      downloaded_at: string
      instruments: number
      contracts: number
      contracts_nse: number
      contracts_bse: number
      skipped_rows: number
      changes: number
      previous_day: Day | null
      file_name: string
      file_bytes: number
    }
  | { state: 'failing'; tries: number; last_at: string; reason: string; detail: string; next_try_at: string | null; last_list_day: Day | null }

export type SubscriptionsView = { in_use: number; today: number; busiest: number; limit: number | null }

export type Readiness =
  | { state: 'ready' }
  | { state: 'not_tradable'; reasons: string[] }
  | { state: 'waiting'; reason: string }
  | { state: 'not_streaming'; reason: string }

export type NeedView = { today: number; normal: number; normal_strikes: number; busiest: number }

export type Exchange = 'NSE' | 'BSE'

export type PickView = { exchange: Exchange; name: string; picked_at: string; readiness: Readiness; need: NeedView | null; streaming: number }

export type LightLevel = 'off' | 'ok' | 'warn' | 'error'

/** How fresh the streaming prices are (rules P3, P7 and C6); changes only when the state does. */
export type PricesHealth =
  | { state: 'not_streaming' }
  | { state: 'market_closed' }
  | { state: 'opening' }
  | { state: 'fresh' }
  | { state: 'stale'; name: string; since: string | null }
  | { state: 'not_moving' }
  | { state: 'clock_behind' }

/** The header's Data light (rule H1); `code` is the stable reason, such as "prices_stale". */
export type Light = { level: LightLevel; text: string; code: string }

export type MarketDataStatus = {
  provider: 'xts' | null
  server: string | null
  key_store: { kind: 'system' | 'memory'; problem: string | null }
  keys_stored: boolean
  connection: Connection
  session: SessionView | null
  stream: StreamView
  list: ListView
  subscriptions: SubscriptionsView
  picks: PickView[]
  next_login_at: string | null
  prices: PricesHealth
  /** While the stream is down: when Data turns red if it is still down (rule H1). */
  down_turns_red_at: string | null
  light: Light
  /** Grows with every change: an answer to a command can reach the window after the event of a later change. */
  revision: number
}

// ---- Live prices (brief ALG-5 part 5c): read every second while shown, built from the price book.

/** How fresh a spot is: Fresh up to 10 s, then its age up to 60 s, then Stale (rules P3, P7). */
export type SpotState =
  | { state: 'no_price' }
  | { state: 'closed' }
  | { state: 'opening' }
  | { state: 'fresh' }
  | { state: 'aging'; seconds: number }
  | { state: 'stale' }
  | { state: 'ahead_of_clock' }

export type SpotRow = {
  name: string
  exchange: Exchange
  kind: 'index' | 'stock'
  header: boolean
  picked_for: string[]
  price: DecimalText | null
  close: DecimalText | null
  change: DecimalText | null
  change_percent: DecimalText | null
  updated_at: string | null
  state: SpotState
}

export type ClockView =
  | { state: 'not_checked' }
  | { state: 'within' }
  | { state: 'behind'; seconds: number; too_far: boolean }
  | { state: 'late'; seconds: number }

export type FeedView = {
  last_tick_at: string | null
  updates_last_minute: number
  spot_only: boolean
  dropped: number
  clock: ClockView
  last_candle: { name: string; minute: string } | null
}

export type TradeView = { price: DecimalText; at: string }

export type StrikeVerdict =
  | 'chosen'
  | 'not_smallest'
  | 'outside_window'
  | 'no_call'
  | 'no_put'
  | 'call_too_old'
  | 'put_too_old'
  | 'call_ahead_of_clock'
  | 'put_ahead_of_clock'

export type StrikeRowView = { strike: DecimalText; call: TradeView | null; put: TradeView | null; difference: DecimalText | null; verdict: StrikeVerdict }

export type ExpiryWindow = {
  expiry: Day
  role: 'new_trades' | 'expiring_today' | 'expiring_next_trading_day' | null
  chooses: boolean
  atm: DecimalText | null
  window_low: DecimalText | null
  window_high: DecimalText | null
  streaming_low: DecimalText | null
  streaming_high: DecimalText | null
  strikes: number
  options: number
  chosen: DecimalText | null
  rows: StrikeRowView[]
}

export type WindowView = { exchange: Exchange; name: string; spot_name: string; spot: DecimalText | null; spot_state: SpotState; expiries: ExpiryWindow[] }

export type PricesView = { at: string; market_open: boolean; next_open: string | null; feed: FeedView; spots: SpotRow[]; windows: WindowView[] }

export type TickersView = { at: string; market_open: boolean; tickers: SpotRow[] }

export type MdCheckState = 'pass' | 'warning' | 'fail' | 'not_checked'

/** One Check now result; a part between double asterisks is shown in bold. */
export type MdCheck = { code: string; title: string; state: MdCheckState; detail: string }

export type CheckReport = { checked_at: string; took_ms: number; trace_id: string; checks: MdCheck[] }

/** One line of the Market Data connection log. */
export type LogRow = { event_id: number; at: string; event: string; detail: string; trace_id: string }

export type RowStatus = { state: 'not_picked' } | { state: 'not_tradable'; reasons: string[] } | { state: 'picked'; readiness: Readiness }

export type InstrumentRow = {
  exchange: Exchange
  name: string
  kind: 'index' | 'stock'
  spot: DecimalText | null
  lot_size: number | null
  lot_size_later: number | null
  freeze_quantity: number | null
  strike_gap: DecimalText | null
  nearest_expiry: Day | null
  nearest_expiry_closed: boolean
  picked: boolean
  status: RowStatus
}

export type ChangeRow = {
  exchange: Exchange
  name: string
  change: 'instrument_added' | 'instrument_gone' | 'lot_size' | 'freeze_quantity' | 'strike_gap' | 'expiries_added' | 'expiries_gone'
  from_expiry: Day | null
  before: string | null
  after: string | null
  expiries: Day[]
  picked: boolean
}

export type HolidayView = { date: Day; name: string }

export type CalendarView = {
  today: Day
  today_kind: 'trading' | 'weekend' | 'holiday' | 'unknown'
  today_holiday: string | null
  next_trading_day: Day
  expiring_next_trading_day: string[]
  next_holiday: HolidayView | null
  years: { year: number; holidays: HolidayView[]; sources: string[]; approved_on: Day; decision: string }[]
  warnings: ({ kind: 'year_missing'; year: number } | { kind: 'day_unknown'; date: Day })[]
}

export type InstrumentsView = {
  list: { trading_day: Day; downloaded_at: string; instruments: number; instruments_nse: number; instruments_bse: number } | null
  last_list_day: Day | null
  connected: boolean
  subscriptions: SubscriptionsView
  rows: InstrumentRow[]
  changes: { previous_day: Day | null; rows: ChangeRow[] }
  calendar: CalendarView
}

export type ExpiryRow = {
  expiry: Day
  kind: 'weekly' | 'monthly'
  lot_size: number | null
  freeze_quantity: number | null
  strikes: number
  role: 'new_trades' | 'expiring_today' | 'expiring_next_trading_day' | null
  closed: 'weekend' | 'holiday' | null
  holiday_name: string | null
  lot_size_differs: boolean
}

export type InstrumentDetails = {
  exchange: Exchange
  name: string
  kind: 'index' | 'stock'
  spot: { value: DecimalText | null; name: string; exchange: Exchange } | null
  lot_size: number | null
  lot_size_change: { lot_size: number; from_expiry: Day } | null
  freeze_quantity: number | null
  largest_order: { lots: number; units: number } | null
  strike_gap: DecimalText | null
  tick_size: DecimalText | null
  expiry_kinds: string
  expiries: ExpiryRow[]
  problems: string[]
  pick: PickView | null
  picking: { need: NeedView | null; free: number | null; limit: number | null; fits: boolean } | null
}

/** A failed command, RFC 9457 shape (standard 12.3). */
export type Problem = { type: string; title: string; status: number; detail: string; code: string; trace_id: string }

export type CheckName = 'settings' | 'log_folder' | 'database' | 'alert_receiver'
export type CheckState = 'passed' | 'failed' | 'skipped'
export type Check = { name: CheckName; state: CheckState; detail: string }

/** Why start-up stopped (decision 0023, pick 1). Paths under the home folder start with ~. */
export type StartupReport = { trace_id: string; checks: Check[]; settings_file: string; log_folder: string; log_file: string | null }

export type VersionInfo = { version: string; commit: string; built_at: string; environment: 'dev' | 'prod' }

/** "About this copy". Paths under the home folder start with ~. */
export type About = {
  version: string
  commit: string
  built_at: string
  mode: TradingMode
  database: string
  alert_receiver: string
  settings_file: string
  log_folder: string
  log_file: string
}

type Phase =
  | { state: 'starting' }
  | { state: 'running'; about: About; health: Health }
  | { state: 'failed'; report: StartupReport }
  /** quitting: the engine stops in order, then the app exits */
  | { state: 'stopping' }

/** The desktop shell's state; `revision` grows with every change, so a late answer never replaces a newer one. */
export type AppState = Phase & { revision: number; version: VersionInfo }

// ---- Client accounts and the daily broker login (brief ALG-6 part 6a). Never a key, secret, access token or session
// token: those stay in the engine and the computer's key store.

export type Provider = 'xts'
/** An investor key trades for one client; a dealer key for several (every call then names the client). */
export type KeyKind = 'investor' | 'dealer'

/** How an account stands (rules B4-B6, A9). */
export type AccountState =
  | { state: 'logged_in' }
  | { state: 'log_in_needed' }
  | { state: 'ended'; at: string; reason: string }
  | { state: 'no_login_needed'; next_trading_day: Day }
  | { state: 'keys_unavailable'; problem: string }
  | { state: 'unlinked' }

export type AccountView = {
  account_id: string
  name: string
  provider: Provider
  server: string
  return_url: string
  client_code: string
  key_kind: KeyKind
  state: AccountState
  /** the current session's login time, while one counts */
  logged_in_at: string | null
  /** the IST day of the last finished login */
  last_login_day: Day | null
  /** the current session's exchange segments, such as "NSE F&O" */
  segments: string[]
  /** F&O segments the account cannot trade (rule C7) */
  cannot_trade: string[]
  /** the latest session check, if it failed without ending the session */
  check_failed: { at: string; reason: string } | null
  created_at: string
  unlinked_at: string | null
}

export type Purpose = 'add' | 'log_in' | 'link_again' | 'change_keys'

export type LoginStage = { stage: 'waiting' } | { stage: 'finishing' } | { stage: 'pick_client'; client_codes: string[] }

/** The login under way (one at a time, rule B7). */
export type LoginView = {
  login_id: string
  account_id: string | null
  account_name: string
  purpose: Purpose
  stage: LoginStage
  /** the broker's login page, host and path only, such as "xts.example.com/interactive" */
  page_host: string
  started_at: string
  /** when the login is cancelled if it has not ended */
  deadline: string
}

export type CancelReason = 'window_closed' | 'you_cancelled' | 'timed_out' | 'window_failed'

export type LoginResult =
  | {
      result: 'logged_in'
      client_code: string
      key_kind: KeyKind
      session_day: Day
      segments: string[]
      cannot_trade: string[]
      next_login_day: Day
    }
  | { result: 'failed'; code: string; detail: string; trace_id: string }
  | { result: 'cancelled'; reason: CancelReason }

/** How the latest login ended. */
export type LoginOutcome = {
  login_id: string
  account_id: string | null
  account_name: string
  purpose: Purpose
  at: string
  result: LoginResult
}

export type AccountsStatus = {
  key_store: { kind: 'system' | 'memory'; problem: string | null }
  /** linked accounts first, each group oldest first */
  accounts: AccountView[]
  login: LoginView | null
  last_login: LoginOutcome | null
  light: Light
  revision: number
}

/** One line of the account history, from the audit log. */
export type HistoryRow = { audit_id: number; at: string; event: string; account_id: string | null; account_name: string; detail: string }

/** One line of the broker session log (rule C6). */
export type SessionLogRow = {
  event_id: number
  account_id: string | null
  account_name: string
  at: string
  event: string
  detail: string
  trace_id: string
}

// ---- The account at the broker (brief ALG-6 part 6b, rules C1-C5): read-only. Amounts are the broker's, as decimal
// text; times are UTC instants, shown in IST.

export type ReadKind = 'margin' | 'orders' | 'positions'

/** The latest session check (rule B6), or a tick that found no session to check. */
export type LastCheck = { at: string } & (
  | { result: 'valid' }
  | { result: 'no_session' }
  | { result: 'ended'; reason: string }
  | { result: 'failed'; reason: string }
)

/** The broker's balance (rule C2): available margin is "net margin available" (cash + collateral − used). */
export type MarginView = {
  read_at: string
  available: string
  cash_available: string
  collateral: string
  margin_used: string
  /** the broker's mark-to-market */
  mtm: string | null
}

/** An option named from the day's instrument list: NIFTY 22 Dec 2026 24300 PE. */
export type ContractView = { instrument: string; exchange: Exchange; expiry: Day; strike: string; option: 'CE' | 'PE'; lot_size: number }

/** One order of the broker's order book. */
export type OrderRow = {
  order_id: string
  placed_at: string | null
  /** the option, when the day's list holds it */
  contract: ContractView | null
  /** the broker's segment name (NSEFO) and instrument id, shown when the list does not name the contract */
  segment: string
  instrument_id: number
  side: 'buy' | 'sell' | null
  /** the broker's words: Market, Limit, StopLimit, StopMarket */
  order_type: string
  price: string | null
  stop_price: string | null
  quantity: number
  filled_quantity: number
  /** only when something filled */
  average_price: string | null
  /** the broker's words: New, Open, PartiallyFilled, Filled, Cancelled, Rejected, ... */
  status: string
  /** why the broker cancelled or rejected it */
  reason: string
  /** placed by a strategy run (by its tag; rule C4): always false until step 5 places orders */
  from_app: boolean
}

/** One net position at the broker. */
export type PositionRow = {
  contract: ContractView | null
  symbol: string | null
  segment: string
  instrument_id: number
  product: string
  net_quantity: number
  buy_average: string | null
  sell_average: string | null
  mtm: string | null
  from_app: boolean
}

/** The latest failed read: the screen keeps the last values, marked with their time. */
export type RefreshFailed = { at: string; reason: string; next_try_at: string; kinds: ReadKind[] }

/** The Interactive API screen's view of one account. */
export type BrokerView = {
  account_id: string
  last_check: LastCheck | null
  /** this session's latest margin; null before the first read or without a session */
  margin: MarginView | null
  /** the latest margin of any session, for the logged-out card; no check uses it */
  last_margin: MarginView | null
  /** newest first */
  orders: { read_at: string; rows: OrderRow[] } | null
  positions: { read_at: string; rows: PositionRow[]; total_mtm: string | null } | null
  refresh_failed: RefreshFailed | null
  /** what is being read now */
  reading: ReadKind[]
  /** whether the day's instrument list is there to name the contracts */
  contracts_named: boolean
}

/** A read at the broker ended (rules C2 and C3): a margin read gives the available margin, a failed one its retry. */
export type BrokerReadEvent = {
  kind: 'broker_read'
  account_id: string
  account_name: string
  read: ReadKind
  at: string
  margin_available: string | null
  failed: string | null
  next_try_at: string | null
}

// ---- Strategies and the alert mapping (brief ALG-7 part 7a). A strategy's secret code never reaches the window: the
// view says only where it stands, and "Copy secret code" puts it on the clipboard from the engine.

/** A side as the engine names it. */
export type SideName = 'long' | 'short' | 'flat'

/** What Add strategy started from (rule A5). */
export type PresetName = 'adc_tf' | 'ema_band' | 'other'

/** Where a strategy's secret code stands; never the code itself (rule A10). */
export type SecretState = { state: 'kept' } | { state: 'missing' } | { state: 'unreadable'; problem: string } | { state: 'development' }

/** Whether the instrument list holds an alert row's instrument. */
export type Listing = 'today' | 'last_list' | 'not_listed' | 'no_list'

export type LastMessageView = {
  side: string
  candle_time: string
  received_at: string
  script_version: string | null
  decision_id: number
  /** sent from this PC (127.0.0.1), such as by "just send-alert" */
  from_this_pc: boolean
  /** rule E4: its script version is not the newest copy's */
  version_differs: boolean
}

export type NotFollowedView = { received_at: string; outcome: 'ignored' | 'rejected'; reason: string; candle_time: string | null; decision_id: number | null }

/** Rule D4: an alert row's on-time light. */
export type RowLightView = { state: 'market_closed' } | { state: 'on_time' } | { state: 'quiet'; last_today: string | null } | { state: 'retired' }

/** One alert row (rule D3). */
export type AlertRowView = {
  alert_row_id: string
  exchange: Exchange
  instrument: string
  name_in_messages: string
  /** from the latest instrument list; null when that list does not hold it */
  kind: 'index' | 'stock' | null
  listed: Listing
  picked: boolean
  added_at: string
  last: LastMessageView | null
  accepted_today: number
  not_followed_today: number
  /** the newest few of today's messages that were not followed, newest first */
  not_followed: NotFollowedView[]
  light: RowLightView
}

/** Rule C4: an instrument its messages named today without an alert row. */
export type NotMappedView = { instrument: string; count: number; last_at: string }

export type ValueView = { name: string; value: string }

export type ScriptCopyView = { script_id: string; added_at: string; version: string; file_name: string | null; bytes: number; values: ValueView[] }

/** Rule E4: the script version its newest accepted message named. */
export type MessageVersionView = { version: string; since: string; matches_newest_copy: boolean }

/** One line of a strategy's history, from the audit log; never the secret code. */
export type StrategyHistoryRow = { audit_id: number; at: string; event: string; what: string; detail: string }

export type StrategyView = {
  strategy_id: string
  name: string
  preset: PresetName
  candle_minutes: number
  /** rule A7: the messages expected per day and the day's last candle, by its start ("15:29") */
  messages_per_day: number
  last_candle: string
  /** shorter than a candle when the session ends first (EMA Band's 15:25 candle lasts 5 minutes) */
  last_candle_minutes: number
  /** in the order long, short, flat */
  sides: SideName[]
  alert_after_secs: number
  square_off_after_secs: number
  development: boolean
  added_at: string
  retired_at: string | null
  secret: SecretState
  rows: AlertRowView[]
  not_mapped: NotMappedView[]
  /** newest first; the first is in use (rule E3) */
  copies: ScriptCopyView[]
  message_version: MessageVersionView | null
  /** newest first */
  history: StrategyHistoryRow[]
}

/** A preset of Add strategy (rule A5); Other leaves the name, candle length and times empty. */
export type PresetView = {
  preset: PresetName
  label: string
  name: string
  candle_minutes: number | null
  sides: SideName[]
  alert_after_secs: number | null
  square_off_after_secs: number | null
  values: ValueView[]
}

/** The Strategies screen. */
export type StrategiesView = {
  as_of: string
  /** the DEMO strategy first, then active strategies oldest first, then retired ones, the latest retired first */
  strategies: StrategyView[]
  presets: PresetView[]
  key_store: 'system' | 'memory'
  /** where the local receiver listens, "127.0.0.1:8443/hooks/tradingview" */
  receiver: string
  market_open: boolean
  next_open: string
}

/** A script copy with its text (View, rule E3). */
export type ScriptText = ScriptCopyView & { strategy_id: string; in_use: boolean; text: string }

/** An instrument Add alert offers (rule D2). */
export type InstrumentOption = { exchange: Exchange; name: string; kind: 'index' | 'stock'; picked: boolean; name_in_messages: string }

/** The instruments Add alert offers: the latest list's; `list_day` null when no list was ever downloaded. */
export type InstrumentOptions = { list_day: Day | null; is_today: boolean; instruments: InstrumentOption[] }
