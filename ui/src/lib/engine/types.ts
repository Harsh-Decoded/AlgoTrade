// The engine's contract with the window (Tauri commands and events), mirroring the Rust types field for field. JSON
// is snake_case everywhere, like the alert receiver's. Instants are RFC 3339 strings in UTC (read them with
// lib/format toMs); ids that also appear in the log are 32 hex digits.

/** Paper fills in the paper ledger; Live sends real orders to the broker (brief ALG-9 B1). */
export type TradingMode = 'paper' | 'live'

export type DatabaseHealth = { state: 'up'; since: string; server: string } | { state: 'down'; since: string; problem: string }

export type ReceiverState = 'listening' | 'refusing'

export type Health = {
  database: DatabaseHealth
  receiver: ReceiverState
  /** such as "127.0.0.1:8442/hooks/tradingview" */
  receiver_address: string
  /** how often the engine checks the database (the banner's countdown) */
  recheck_secs: number
}

export type Outcome = 'accepted' | 'ignored' | 'rejected'

export type DecisionSummary = {
  action: string
  reason: string
  decided_at: string
  latency_us: number
  /** each strategy run's own decision on the message, in the order they decided (brief ALG-8 B1) */
  runs: RunDecisionLine[]
}

/**
 * One run's decision on a message: what it held, the operation it started or `no_action`, and why; and what became of
 * the operation (brief ALG-8 B8): `placed` when orders went out, otherwise `not_placed`, `margin_short` or
 * `margin_not_checked`; null for no action and while the orders are being prepared.
 */
export type RunDecisionLine = {
  run_id: string
  label: string
  held: string
  action: string
  reason: string
  outcome: 'placed' | 'not_placed' | 'margin_short' | 'margin_not_checked' | null
  /** margin_short: the money missing, "845433.25" */
  missing: string | null
  /** not_placed, margin_not_checked: why, such as "no strike qualified within 10 seconds" */
  detail: string | null
}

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
  | { kind: 'alert_address'; status: AlertAddressStatus }
  | { kind: 'runs'; runs: RunsPublished }
  | { kind: 'records' }
  /** Settings' test alert (brief ALG-8c F3): a pop-up like an alert's, marked Test where it is kept */
  | { kind: 'test_notice'; title: string; text: string; at: string }
  /** an alert was kept (rule B1): the bell and the Alerts tab read again */
  | { kind: 'notice_kept'; notice_id: number }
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

/** The subscription requests that wait for their turn, and the pace they keep (rule P5); `problem` is why the last one goes again. */
export type RequestsView = { next_at: string; per_request: number; seconds_apart: number; problem: { refused: boolean; reason: string } | null }

export type Readiness =
  | { state: 'ready' }
  | { state: 'not_tradable'; reasons: string[] }
  | { state: 'waiting'; reason: string }
  | { state: 'subscribing'; reason: string }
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
  /** from 15:30 to 15:45: spot stands still, options trade (brief ALG-24 N5) */
  | { state: 'spot_ended' }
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
  requests: RequestsView | null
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

/** How fresh a spot is: Fresh up to 10 s, then its age up to 60 s, then Stale (rules P3, P7); ended from 15:30 to 15:45 (brief ALG-24 N5). */
export type SpotState =
  | { state: 'no_price' }
  | { state: 'closed' }
  | { state: 'ended' }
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
export type Problem = {
  type: string
  title: string
  status: number
  detail: string
  code: string
  trace_id: string
  /** a form's problems, field by field, in the words shown next to each field; only on a form's answer */
  fields?: Record<string, string>
}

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
  /** The level in use, from the settings file (brief ALG-8c F4). */
  log_level: string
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
  /** what its login sends as the API version; null sends none (brief ALG-12 V1-V4) */
  api_version: string | null
  /** how its login is made: with the key and secret, or on the broker's page (brief ALG-13 W1) */
  login_method: LoginMethod
  /** the switch "Log in by itself" (brief ALG-25 J11); shown and used only with the key and secret */
  log_in_by_itself: boolean
  return_url: string
  client_code: string
  key_kind: KeyKind
  state: AccountState
  /** the current session's login time, while one counts */
  logged_in_at: string | null
  /** the app made the current session's login by itself (brief ALG-25 J10) */
  logged_in_by_app: boolean
  /** the logins the app makes to the account by itself; null when every login is yours (brief ALG-25 J1) */
  app_login: AppLogin | null
  /** the IST day of the last finished login */
  last_login_day: Day | null
  /** the current session's exchange segments, such as "NSE F&O" */
  segments: string[]
  /** F&O segments the account cannot trade (rule C7) */
  cannot_trade: string[]
  /** the latest session check, if it failed without ending the session */
  check_failed: { at: string; reason: string } | null
  /** what its live orders carry for the broker's algo ID (brief ALG-9 D1) */
  algo: AlgoChoice
  created_at: string
  unlinked_at: string | null
}

/** How an account logs in to the broker (brief ALG-13 W1): the key and secret alone, or the broker's own login page. */
export type LoginMethod = 'key_and_secret' | 'broker_page'

/** The logins the app makes to an account by itself (brief ALG-25): what it is doing, and its next 08:25 login. */
export type AppLogin = { next_at: string } & AppLoginState

export type AppLoginState =
  /** nothing to do before `next_at` */
  | { state: 'scheduled' }
  /** a try is under way, or the last one failed for a reason that may pass; `cause` such as "The broker does not answer" */
  | { state: 'trying'; under_way: boolean; cause: string | null; next_try_at: string | null }
  /** refused: no try before `next_at` */
  | { state: 'refused'; at: string; refusal: Refusal }
  /** the broker ended the session 3 times in 10 minutes: no try before `next_at` */
  | { state: 'stopped'; at: string }
  /** you logged out: no try before `next_at` */
  | { state: 'logged_out'; at: string }

/** Why the app's login was refused, by the broker (its words) or by the app, and what to do, such as "Check the key and
 * secret"; `in_edit`: that is on the account's form. */
export type Refusal = { by_broker: boolean; reason: string; advice: string; in_edit: boolean }

/** An account's algo ID for its live orders: not set yet, marked not needed, or the ID and category the broker gave. */
export type AlgoChoice = { choice: 'not_set' } | { choice: 'not_needed' } | { choice: 'set'; id: string; category: string | null }

export type Purpose = 'add' | 'log_in' | 'link_again' | 'change_keys'

export type LoginStage =
  /** a login with the key and secret (brief ALG-13 W4): the app asks the broker's server (host and port) for the session */
  | { stage: 'logging_in'; server: string }
  | { stage: 'waiting' }
  | { stage: 'finishing' }
  | { stage: 'pick_client'; client_codes: string[] }

/** The login under way (one at a time, rule B7). */
export type LoginView = {
  login_id: string
  account_id: string | null
  account_name: string
  purpose: Purpose
  stage: LoginStage
  /** the broker's login page, host and path only, such as "xts.example.com/interactive"; null for a login with the key
   * and secret, which has no page (brief ALG-13 W5) */
  page_host: string | null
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
  /** the next trading day after today: the next login is due before its open */
  next_trading_day: Day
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
  /** placed by a strategy run (by its tag; rule C4, brief ALG-9 G3) */
  from_app: boolean
  /** the live run that placed it, from its tag "R12-48213" (brief ALG-9 C11, G3) */
  run_number: number | null
  /** that tag, shown beside the run's name (E4) */
  run_tag: string | null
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
  /** where the local receiver listens, "127.0.0.1:8442/hooks/tradingview" */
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

// ---- The alert address and the Received tab (brief ALG-7 part 7b). The certificate's private key and the Let's
// Encrypt account key never reach the window: the view says only where they are kept.

/** Why the alert address does not work. */
export type AddressProblem =
  | { kind: 'port'; text: string }
  | { kind: 'check_failed'; text: string; at: string }
  | { kind: 'no_certificate'; text: string; at: string }
  | { kind: 'expired'; at: string }
  | { kind: 'not_yet_valid'; from: string }
  | { kind: 'key_missing' }

/** The alert address in one word (the Setup tab's status, the light and the Dashboard signal). */
export type AddressState =
  | { state: 'not_set' }
  | { state: 'ready' }
  | { state: 'getting' }
  | { state: 'not_working'; problem: AddressProblem }
  | { state: 'working' }

/** A first certificate, or the renewal of the one in use. */
export type AttemptKind = 'first' | 'renewal'

export type CertificateBrief = {
  domain: string
  issuer: string
  not_before: string
  not_after: string
  /** whole days of its life */
  length_days: number
  /** whole days left now */
  days_left: number
  /** rule F8: when it is renewed */
  renew_from: string
  /** Let's Encrypt's renewal window, when it gave one */
  window: { start: string; end: string } | null
  got_at: string
}

/** Rule F8: renewals failing since, why, and the next try. */
export type RenewalFailing = {
  since: string
  reason: string
  next_try: string | null
  /** fewer whole days are left than the alert threshold: it alerts once a day and the light is amber */
  alerting: boolean
}

/** A message from outside this PC. */
export type MessageBrief = { at: string; strategy: string | null; instrument: string | null; handled_us: number }

/** The newest alert address event, for the status bar. */
export type AddressEvent = { at: string; text: string; level: 'warning' | 'error' | null }

/** Rule H1: an alert row quiet past its strategy's alert time in market hours. */
export type QuietRow = { strategy: string; instrument: string; last_today: string | null }

/** What the header light, the Dashboard signal, the status bar and the top of the Setup tab need. */
export type AlertAddressStatus = {
  state: AddressState
  /** rule H1 (PICK 26), but for the database: while it is not reachable the light is red whatever this says */
  light: Light
  domain: string | null
  port: number | null
  /** "https://alerts.yourdomain.example/hooks/tradingview", once saved */
  address: string | null
  /** the receiver on this PC, "127.0.0.1:8442" */
  local_receiver: string
  getting: { kind: AttemptKind; since: string } | null
  certificate: CertificateBrief | null
  renewal: RenewalFailing | null
  last_message: MessageBrief | null
  quiet: QuietRow[]
  latest: AddressEvent | null
}

/** What the alert domain pointed to when last checked (rule F7). */
export type DnsCheck =
  | { state: 'points_to'; addresses: string[]; checked_at: string }
  | { state: 'ipv6_only'; checked_at: string }
  | { state: 'not_found'; problem: string; checked_at: string }

/** An allowed sender (rule F5). */
export type SenderView = { address: string; tradingview: boolean; last_message: string | null }

/** The Setup tab: steps 1 to 6, the certificate and the allowed senders. */
export type AlertAddressView = {
  status: AlertAddressStatus
  /** the port the alert address may not use: the receiver on this PC's */
  local_port: number
  /** step 2's first value */
  suggested_port: number
  dns: DnsCheck | null
  /** this PC's address on its network, for the router's rule */
  lan_address: string | null
  listening_since: string | null
  /** steps 3 and 4: proved by Let's Encrypt's check */
  proved_at: string | null
  /** Let's Encrypt's checks for this domain that failed in the last hour (it allows 5) */
  failed_checks: number
  checks_free_at: string | null
  /** the Subscriber Agreement, agreed when the Let's Encrypt account was made */
  agreed: { at: string; terms_url: string | null } | null
  terms_url: string
  senders: SenderView[]
  senders_are_tradingview: boolean
  /** TradingView's published addresses (Reset to TradingView's four) and the most the list holds */
  tradingview_senders: string[]
  max_senders: number
  dropped_today: { total: number; addresses: number }
  first_message: MessageBrief | null
  /** whether the market is open now (messages may come any minute) */
  market_open: boolean
  /** when the next session opens; messages start a minute later */
  next_open: string
  key_store: 'system' | 'memory'
}

/** The Received tab's filter chips. */
export type ResultFilter = 'all' | 'traded' | 'no_action' | 'ignored' | 'rejected'

/** Where a page starts: after this row (newest first). */
export type ReceivedCursor = { received_at: string; receipt_id: string }

export type ReceivedQuery = { filter: ResultFilter; search: string; after: ReceivedCursor | null }

/** Who sent a message (rule F5). */
export type SenderKind = 'trading_view' | 'this_pc' | 'other'

export type ReceivedRow = ReceiptRow & {
  /** the sender's address without its port */
  from: string
  sender: SenderKind
  /** when its candle ended, for a message that named a strategy and a candle time */
  candle_end: string | null
}

/** Today's messages by result; the search does not change them. */
export type ReceivedCounts = { all: number; traded: number; no_action: number; ignored: number; rejected: number }

export type ReceivedPage = {
  rows: ReceivedRow[]
  counts: ReceivedCounts
  /** today's first message */
  first_at: string | null
  /** whether a message was ever received */
  ever: boolean
  /** midnight IST of the day shown */
  day_start: string
  /** more rows follow these */
  more: boolean
}

/** Rule E4: the message's script version against the strategy's newest dated copy, as they are now. */
export type VersionState = { state: 'newest_copy' } | { state: 'differs'; newest: string } | { state: 'no_copy' } | { state: 'not_checked' }

/** What an accepted message carried besides its side (rule B2). */
export type MessageFacts = {
  previous_side: string | null
  side_since: string | null
  /** as stored, "24180.5500" */
  side_since_price: string | null
  script_version: string | null
  version: VersionState
}

export type CheckLine = { passed: boolean; text: string }

/** One message in full. */
export type ReceivedDetail = ReceivedRow & {
  /** the answer the sender got */
  http_status: number
  /** the body as received, with the secret code removed */
  body: string
  message: MessageFacts | null
  /** the checks in order (rules C1-C9), up to the one that decided */
  checks: CheckLine[]
}

// ---- Strategy runs on paper (brief ALG-8 part 8a). Amounts and prices are decimal strings ("214714.50"); `null` is
// "unknown" (rule E6), never zero. Times are RFC 3339 instants; days are "2026-12-22".

/** Every run's card, the paper ledgers, the day's schedule and the Stop new orders switch, as last published. */
export type RunsPublished = {
  /** `null` before the runs service has started */
  at: string | null
  /** runs that are not stopped first, by number; then stopped ones, most recently stopped first */
  runs: RunCard[]
  switch: SwitchView
  ledgers: LedgerCard[]
  /** every run's timed actions still to come, soonest first (the status bar shows the first) */
  schedule: ScheduledAction[]
  market_open: boolean
  /** the last match of the runs' records with the paper ledger, at start-up or each minute (brief ALG-8b B5) */
  last_match: LastMatch | null
  /** the header's Live switch (brief ALG-9 A1) */
  live_switch: { on: boolean; since: string | null }
  /** each client account's last match with the broker (E6): Interactive API's Position match card */
  broker_matches: BrokerMatchView[]
}

/** An account's last match of its live runs with the broker's positions (brief ALG-9 E1 to E4, E6). */
export type BrokerMatchView = {
  account_id: string
  account_name: string
  at: string
  kind: 'start_up' | 'minute'
  outcome: 'matched' | 'differs' | 'not_read'
  /** the contracts the account's live runs hold or the broker shows: the runs' first */
  contracts: ContractMatch[]
  /** why the positions could not be read */
  detail: string | null
}

export type ContractMatch = {
  segment: string
  instrument_id: number
  /** "NIFTY 22 Dec 24300 PE", or the broker's symbol for a contract no run holds */
  contract: string
  /** the broker's net quantity, in units */
  broker_units: number
  /** what the account's live runs hold, summed, in units */
  runs_units: number
  /** the live runs holding it, by number */
  runs: number[]
  /** `sat_out`: a live run's orders were out in it, so it was not compared this time (PICK 110) */
  state: 'matches' | 'differs' | 'not_from_app' | 'sat_out'
  /** units in one lot, from the runs' lines or the day's list; `null` when the list does not hold it (9b B5) */
  lot_size: number | null
}

/** How a live run's orders go to the broker (brief ALG-9 B9, Q-22). */
export type LiveOrdersView = {
  order_type: 'limit' | 'market'
  limit_room_percent: DecimalText
  retry_after_secs: number
  retries_at_best: number
  /** "Limit 1% · not filled in 10 s: 1 try at the new best price, then 1 with 2% room" */
  words: string
}

/** A live run's Broker match line (E6). */
export type BrokerMatchLine = { outcome: 'matched' | 'differs' | 'not_read' | 'waiting'; at: string | null; words: string }

/** One match of the runs' records with the paper ledger (rules G1, G2); each run it did not match needs attention. */
export type LastMatch = { at: string; kind: 'start_up' | 'minute'; matched: string[]; not_matched: string[] }

export type RunStatus = 'following' | 'paused' | 'stopped'
export type LightToneWord = 'ok' | 'warn' | 'error' | 'off'

/** One run (rule I1). */
export type RunCard = {
  run_id: string
  /** the run's tag on its orders (rule C9) */
  run_number: number
  label: string
  mode: TradingMode
  /** a live run's orders (brief ALG-9 B9); `null` for a paper run */
  live_orders: LiveOrdersView | null
  /** a live run's last match with the broker (E6); `null` for a paper run */
  broker_match: BrokerMatchLine | null
  strategy_id: string
  strategy_name: string
  candle_minutes: number
  alert_row_id: string
  exchange: Exchange
  instrument: string
  account_id: string
  account_name: string
  lots: number
  lot_size: number | null
  units: number | null
  settings: RunSettingsView
  started_at: string
  stopped_at: string | null
  status: RunStatus
  /** the pause or stop reason, such as `margin_short`, `by_owner`, `max_loss` */
  status_reason: string | null
  status_words: string
  /** the rules' state, such as `entering_long`, `needs_attention` (rule A1) */
  state: string
  /** "Entering Long (waiting for fills)" (rule I2; addendum F.7) */
  state_words: string
  operation: string | null
  attention: { code: string; words: string } | null
  /** what the run waits for before it can send an order (rule A11) */
  waiting: { code: string; words: string } | null
  /** an opening being prepared: the strike from live prices and the margin, for up to 10 s (Q-17) */
  preparing: { since: string; until: string; words: string; decision_id: number } | null
  /** a change not made for want of fresh prices; red until the next message (rule I3) */
  not_placed_at: string | null
  roll_waits_for_message: boolean
  hedge_buy_waits_for_message: boolean
  /** Modify's settings are saved once the run has squared off (rule F2) */
  modify_pending: boolean
  light: { tone: LightToneWord; words: string; short: string }
  signal: SignalView
  money: MoneyView
  positions: PositionLine[]
  positions_open: DecimalText | null
  margin_blocked: DecimalText
  /** something it holds or is opening went ahead without a margin figure, so it blocks nothing for it (rule Y3) */
  margin_not_known: boolean
  decision_id: number | null
  schedule: ScheduledAction[]
}

export type StartSetting = 'enter_at_once' | 'wait_for_new_side'

export type RunSettingsView = {
  max_loss: DecimalText | null
  start_setting: StartSetting
  alert_after_secs: number
  square_off_after_secs: number
  hedge_on: boolean
  hedge_distance: DecimalText
  /** "15:15" */
  hedge_buy_at: string
  hedge_sell_at: string
  roll_at: string
  /** a paper run keeps the defaults, which Modify to Live shows (brief ALG-9 B9) */
  live_orders: LiveOrdersView
}

/** The signal card (addendum F.2). */
export type SignalView = {
  side: string | null
  side_since: string | null
  side_since_price: DecimalText | null
  candle_time: string | null
  received_at: string | null
  decision_id: number | null
  /** the last message was not traded when it came and is matched at 09:15 (rule B5, brief ALG-24 N9) */
  kept: boolean
  watch: 'on_time' | 'late' | 'market_closed' | 'off'
  late_since: string | null
  /** when the light turns red without a message */
  late_at: string | null
  /** when the run squares off without a message */
  square_off_at: string | null
}

/** The money card (rules E1 to E6), before charges. */
export type MoneyView = {
  since_start: DecimalText | null
  booked: DecimalText
  open: DecimalText | null
  trade: DecimalText | null
  has_trade: boolean
  /** the run's number of its open trade (brief ALG-8b E1) */
  trade_number: number | null
  trade_direction: string | null
  trade_entered_at: string | null
  /** spot when the trade's legs were filled (rule E3) */
  trade_entry_spot: DecimalText | null
  points_since_entry: DecimalText | null
  today: DecimalText | null
  max_loss: DecimalText | null
  max_loss_used: DecimalText | null
  max_loss_percent: number | null
  /** a held contract has had no price, or Market Data is down (rule E6) */
  unknown: boolean
}

export type PositionLine = {
  kind: 'call_leg' | 'put_leg' | 'hedge' | 'other'
  /** "NIFTY 15 Dec 24250 CE" */
  contract: string
  instrument_id: number
  expiry: Day
  strike: DecimalText
  option: 'CE' | 'PE'
  side: 'bought' | 'sold'
  lots: number | null
  units: number
  /** `null` while its orders wait for their fill */
  average_price: DecimalText | null
  last_price: DecimalText | null
  /** with no live price (Market Data down): the last price seen and that tick's time (brief ALG-8b B2, K-39) */
  seen_price: DecimalText | null
  seen_at: string | null
  pnl: DecimalText | null
  /** the run's trade these units belong to (brief ALG-8b B4); `null` for an order waiting for its fill */
  trade: number | null
  /** an order of the opening under way that has not filled yet (addendum F.7) */
  waiting: boolean
  /** the run needs attention and its record says it holds this, but the paper ledger does not (brief ALG-8b B5) */
  missing: boolean
  /** a live run's contract: what the broker held at the last match for the account's live runs, in units, signed
   * (bought +, sold -); `null` for a paper run or before a match (brief ALG-9 E6) */
  broker_units: number | null
}

/** A timed action still to come (rule D9). */
export type ScheduledAction = {
  at: string
  run_id: string
  label: string
  kind: 'kept_message' | 'hedge_sale' | 'roll' | 'hedge_buy' | string
  what: string
  /** due already, waiting for the run to be able to send or for its next message */
  waits: boolean
}

/** The Stop new orders switch (rule F5). */
export type SwitchView = { new_orders: 'allowed' | 'stopped'; hedge_buys_run: boolean; rolls_run: boolean; since: string | null }

/** One client account's paper ledger (rules E7 to E9). */
export type LedgerCard = {
  account_id: string
  account_name: string
  mode: TradingMode
  /** `null` until paper money is set */
  period: { number: number; money: DecimalText; started_at: string } | null
  booked: DecimalText
  open: DecimalText | null
  balance: DecimalText | null
  blocked: DecimalText
  available: DecimalText | null
  /** runs on the account that are not stopped */
  runs: number
  open_lines: number
  /** a new period can start only while nothing is open (E9) */
  can_start_new_period: boolean
}

/** One run with its event log, newest first (rule I5). */
export type RunDetail = { card: RunCard; events: EventView[] }

export type EventView = {
  at: string
  /** a folded line's oldest event */
  first_at: string | null
  decision_id: number | null
  first_decision_id: number | null
  /** `message`, `timer`, `owner`, `start_up` or `match` */
  trigger: string | null
  event: string
  reason: string | null
  tone: 'ok' | 'note' | 'warn' | 'error'
  words: string
  detail: string | null
  /** `warn` when the detail itself asks for attention: an opening without a margin figure (rule Y2) */
  detail_tone: 'warn' | null
  /** how many events the line stands for */
  count: number
}

/** The settings a form sends; numbers as typed so a wrong one is answered next to its field. */
export type RunForm = {
  label: string
  /** null until a strategy is chosen */
  strategy_id: string | null
  exchange: string
  instrument: string
  /** null until a client account is chosen */
  account_id: string | null
  lots: string
  /** empty for no limit */
  max_loss: string
  start_setting: StartSetting
  alert_after_secs: number
  square_off_after_secs: number
  hedge_on: boolean
  hedge_distance: string
  hedge_buy_at: string
  hedge_sell_at: string
  roll_at: string
  /** `paper` or `live` (brief ALG-9 B1) */
  mode: TradingMode
  /** Live orders (B9), read only for a live run: `limit` or `market`, the room in % as typed, the retry wait in
   * seconds and the tries at the best price */
  live_order_type: 'limit' | 'market'
  live_limit_room: string
  live_retry_after_secs: number
  live_retries_at_best: number
}

/** The panel beside the New strategy run form. */
export type RunPlan = {
  suggested_label: string | null
  lot_size: number | null
  strategy: { name: string; candle_minutes: number; alert_after_secs: number; square_off_after_secs: number } | null
  will_do: PlanLine[]
  waits_title: string
  waits: WaitLine[]
  /** why it cannot start; empty when it can */
  cannot_start: string[]
  worked_out_at: string
}

export type PlanLine = {
  /** `orders` for a live run only, first */
  key: 'orders' | 'quantity' | 'expiry' | 'at_start' | 'margin' | 'timed' | 'prices'
  label: string
  /** said first, in the live colour: "Real orders at the broker for CLIENT-04." (brief ALG-9 B9) */
  lead: string | null
  words: string
  tone: 'ok' | 'note' | 'warn' | 'error'
}
/** One line of "What it waits for" (paper), or of "What it needs to go live" (brief ALG-9 B2). */
export type WaitLine = { key: 'market_data' | 'login' | 'paper_money' | 'live_switch' | 'algo'; done: boolean; words: string }

/** What Check positions shows (rule F4). */
export type PositionsCheck = {
  run_id: string
  label: string
  mode: TradingMode
  strategy_name: string
  instrument: string
  account_name: string
  lots: number
  attention: { code: string; words: string } | null
  record: string
  lines: PositionLine[]
  ledger_holds: 'nothing' | 'whole_position' | 'other'
  take_words: string | null
  cannot_take: string | null
  can_take: boolean
  can_square_off: boolean
  is_stopped: boolean
  /** a live run's contracts at the broker beside what it holds (brief ALG-9 E5); what can be taken or squared off is
   * then the broker's */
  broker: BrokerCheck | null
}

/** The broker's side of a live run's Check positions (E5). */
export type BrokerCheck = {
  read_at: string
  rows: BrokerShare[]
  /** the account's other live runs holding these contracts, by label: the broker's figures here are less what they hold */
  others: string[]
}

export type BrokerShare = {
  /** "NIFTY 22 Dec 24300 PE" */
  contract: string
  instrument_id: number
  /** what the run's fills hold, in units, signed */
  run_units: number
  /** the broker's net quantity less what the account's other live runs hold in it, in units, signed */
  broker_units: number
}

/** Paper trading's simulated fills of the account's paper period in use, newest first. */
export type FillsPage = { account_id: string; period: number | null; rows: FillRow[]; more: boolean }

export type FillRow = {
  at: string
  run_id: string
  run_label: string
  contract: string
  side: 'bought' | 'sold'
  units: number
  lots: number | null
  /** each order's lots when the line stands for more than one order */
  order_lots: number[]
  price: DecimalText
  /** `ask`, `bid` or `expiry` */
  from: string
  decision_id: number
}

// The records screens (brief ALG-8b; decision 0032; part 9b, decision 0039): Orders, Trades, Trade history and its roll
// log, read from what the strategy runs store, paper and live together (9b A1), each row with the mode it was made in.
// Positions comes from the runs' cards (RunsPublished).

/** A list's sort (rule A4): its time by default, newest first. */
export type SortBy = 'time' | 'run' | 'latency' | 'price' | 'entry' | 'pnl' | 'points'

/** Orders' status chips (rule C5; 9b C3). */
export type OrderStatusFilter = 'open' | 'filled' | 'part_filled' | 'not_filled' | 'cancelled' | 'rejected' | 'not_found'

/** Orders and Trades: one IST trading day of one client account (rules C5, D4). */
export type DayQuery = {
  accountId: string
  /** today (IST) when left out */
  day?: Day
  runId?: string
  /** only one decision's rows (rule A6) */
  decisionId?: number
  /** Orders only */
  status?: OrderStatusFilter
  /** only the rows made in this mode (9b A2); both when left out */
  mode?: TradingMode
  page?: number
  sort?: SortBy
  ascending?: boolean
}

/** Trade history and the roll log: a date range of one client account (rule E5). */
export type HistoryQuery = {
  accountId: string
  /** the earlier of the paper period's first day and the first live order when left out (9b E3) */
  from?: Day
  /** today (IST) when left out */
  to?: Day
  runId?: string
  side?: 'long' | 'short'
  result?: 'profit' | 'loss'
  /** only the rows made in this mode (9b A2); both when left out */
  mode?: TradingMode
  page?: number
  sort?: SortBy
  ascending?: boolean
}

/** A run of the account, for the run filter, with its mode now. */
export type RunName = { run_id: string; run_number: number; label: string; instrument: string; stopped: boolean; mode: TradingMode }

export type OrdersPage = {
  account_id: string
  day: Day
  runs: RunName[]
  summary: OrdersSummary
  /** the openings that sent no order (rule C4), newest first */
  sent_nothing: NotSent[]
  /** the decision picked (rule A6), when one is */
  decision: DecisionView | null
  rows: RunOrderRow[]
  /** the rows the filters match, on every page */
  total: number
  page: number
  page_rows: number
}

export type OrdersSummary = {
  orders: number
  /** of them, live (9b C3) */
  live: number
  filled: number
  /** open, and live orders sent with no answer yet */
  open: number
  part_filled: number
  not_filled: number
  cancelled: number
  rejected: number
  not_found: number
  sent_nothing: number
  within_target: number
  slowest: { run_id: string; decision_id: number; leg: 'call' | 'put' | 'hedge'; latency_us: number; why: string | null } | null
}

/**
 * An order's status (rule C2; 9b C2): a paper order `filled`, `open`, `not_filled` or `cancelled`; a live order also
 * `sent` (no answer yet), `part_filled`, `rejected`, `not_found` or `not_sent`.
 */
export type OrderStatus = 'filled' | 'open' | 'not_filled' | 'cancelled' | 'sent' | 'part_filled' | 'rejected' | 'not_found' | 'not_sent'

/** One order of a run, paper or live (rule C1; 9b C1): one row per child order and try. */
export type RunOrderRow = {
  order_id: string
  mode: TradingMode
  /** a live order: when it was written to go out */
  sent_at: string
  run_id: string
  run_label: string
  decision_id: number
  /** the run's trade it belongs to (rule E1) */
  trade: number | null
  /** such as "Reverse to Short: close the Long" */
  what_for: string
  contract: string
  side: 'buy' | 'sell'
  lots: number
  units: number
  child: number
  children: number
  /** 2 for the paper order sent again after its fill check (rule C8); a live order's try (9a C6) */
  attempt: number
  status: OrderStatus
  /** when it filled: a live order's last execution */
  filled_at: string | null
  /** the best ask (a buy) or best bid (a sell) a paper order filled at; a live order's executions, by their units */
  price: DecimalText | null
  /** how long it waited for a price on its side, in milliseconds */
  waited_ms: number | null
  /** an open order's fill check */
  check_at: string | null
  /** when it was cancelled, rejected or found not to be at the broker */
  cancelled_at: string | null
  /** from the message or timer to sending (rule C10): a live order to being written to go out */
  latency_us: number
  /** above the target, why, when the records know (rule C3; 9b C4) */
  latency_why: string | null
  /** a live order's own facts (9b C1, C2, C4); none for a paper order */
  live: LiveOrderView | null
}

/** What a live order was and what the broker did with it, as the app stored it (9b C1, C2, C4; rule A5). */
export type LiveOrderView = {
  order_type: 'limit' | 'market'
  limit_price: DecimalText | null
  /** the best ask (a buy) or bid (a sell) the limit came from */
  best_price: DecimalText | null
  /** how far the limit stood from it, in % ("best ask 182.45 + 1%") */
  room_percent: DecimalText | null
  tries_at_most: number
  /** the limit tries of its child before it ("Market, after 2 limit tries", in rows stored before ALG-23) */
  limit_tries_before: number
  broker_order_id: string | null
  /**
   * its last state as stored: `answered`, `open`, `part_filled`, `filled`, `cancel_sent`, `cancelled`, `rejected`,
   * `not_sent`, `outcome_unknown`, `found` or `not_found`; null while it has no answer
   */
  state: string | null
  /** the broker's words for a rejection or cancel, or why it was not sent */
  detail: string | null
  filled_lots: number
  /** the broker's executions of it (one Trades row each) */
  executions: number
  /** from sending to the broker's answer ("broker 85 ms") */
  answered_us: number | null
}

export type NotSent = {
  at: string
  mode: TradingMode
  run_id: string
  run_label: string
  decision_id: number
  what_for: string
  /** `not_placed`, `margin_short` or `margin_not_checked` */
  outcome: string
  margin_required: DecimalText | null
  margin_available: DecimalText | null
  margin_freed: DecimalText | null
  missing: DecimalText | null
  detail: string | null
}

export type DecisionView = {
  decision_id: number
  run_id: string
  run_label: string
  /** `message`, `timer`, `owner`, ... */
  trigger: string
  decided_at: string
  /** such as "Reverse to Short" */
  what: string
  /** how long its opening took to price (fresh prices and the margin check), in milliseconds */
  prepared_ms: number | null
  strike: DecimalText | null
  expiry: Day | null
  call_price: DecimalText | null
  put_price: DecimalText | null
  difference: DecimalText | null
  margin_required: DecimalText | null
  margin_available: DecimalText | null
  margin_freed: DecimalText | null
  /** its opening was sent without a margin figure (rule Y2) */
  margin_not_known: boolean
  orders: number
  filled: number
}

export type TradesPage = {
  account_id: string
  day: Day
  runs: RunName[]
  summary: FillsSummary
  rows: TradeFillRow[]
  total: number
  page: number
  page_rows: number
}

export type FillsSummary = {
  fills: number
  /** of them, live executions and positions taken from the broker (9b D3) */
  live: number
  /** fills that name their order (every order fill does) */
  matched: number
  /** the orders those fills filled, each counted once ("4 executions for 3 orders") */
  orders: number
  /** fills with no order: settlements at expiry */
  settlements: number
  /** fills with no order: live positions taken from the broker by Check positions (9b D2) */
  taken: number
  /** the day's orders without a fill: open, not filled, cancelled; live also rejected or not found */
  orders_without_fill: number
}

/** A fill's side; at expiry a sold line is bought back and a bought line sold at intrinsic value (rule D2). */
export type FillSide = 'bought' | 'sold' | 'settled_bought' | 'settled_sold'

/** The price a fill used: a paper fill's best ask or bid, a settlement's intrinsic value, a live execution, or a position taken by Check positions (9b D2). */
export type FillQuote = 'ask' | 'bid' | 'expiry' | 'execution' | 'taken'

export type TradeFillRow = {
  fill_id: string
  mode: TradingMode
  /** a live execution: the exchange's time of it */
  filled_at: string
  run_id: string
  run_label: string
  decision_id: number
  trade: number | null
  contract: string
  side: FillSide
  lots: number | null
  units: number
  price: DecimalText
  quote: FillQuote
  /** the exchange time of the quote it used */
  quote_at: string | null
  /** a settlement's spot */
  spot: DecimalText | null
  order_id: string | null
  /** when its order was sent (a live order: written to go out) */
  sent_at: string | null
  child: number | null
  children: number | null
  /** a paper order's attempt; a live order's try */
  attempt: number | null
  /** from sending to the fill, in milliseconds */
  after_sending_ms: number | null
  /** a live execution: the broker's trade number (9b D1) */
  trade_number: string | null
  /** a live execution's order: the broker's order number */
  broker_order_id: string | null
  tries_at_most: number | null
  /** a live order's lots, and how many of them had filled with this execution ("2 of 5 lots") */
  order_lots: number | null
  lots_so_far: number | null
  /** its number among its order's executions: 2 and on read "3 of 5 lots now" */
  execution: number | null
}

/** The account's first live order (9b E3: "NIFTY ADC TF #2 went live on Thu 17 Dec"). */
export type FirstLive = { at: string; run_id: string; run_label: string }

export type TradeHistory = {
  account_id: string
  /** the paper period in use */
  period: { number: number; started_at: string } | null
  first_live: FirstLive | null
  from: Day
  to: Day
  runs: RunName[]
  /** one card per run, in the order of Running strategies (rule E5), for the mode picked */
  results: RunResult[]
  /** the totals of the trades the filters match, one per mode shown, live first: never added together (9b E2) */
  summaries: HistorySummary[]
  /**
   * every booked rupee in exactly one trade (rule E2; 9b E2), one line per mode: paper when the range is the whole
   * paper period, live when it reaches back to the first live order; the picked run's own
   */
  ties: Tie[]
  rows: TradeRow[]
  /** lines squared off by Check positions that belonged to no trade (rule E3) */
  outside: OutsideRow[]
  total: number
  page: number
  page_rows: number
}

export type RunResult = {
  run_id: string
  run_label: string
  /** its mode now */
  mode: TradingMode
  /** its finished trades in the range, one line per mode it traded in and its mode now, live first (9b E2) */
  lines: ResultLine[]
  open_trade: number | null
  open_direction: string | null
  /** its P&L now; `null` while unknown */
  open_pnl: DecimalText | null
  has_open_trade: boolean
  /** what the run is doing now, such as "Paused · margin short" */
  now_words: string
  status: RunStatus
  stopped_at: string | null
}

export type ResultLine = { mode: TradingMode; finished: number; won: number; lost: number; pnl: DecimalText }

export type HistorySummary = {
  mode: TradingMode
  trades: number
  won: number
  lost: number
  pnl: DecimalText
  average: DecimalText | null
  best: DecimalText | null
  worst: DecimalText | null
}

/** Rule E2: the finished trades + what the open ones booked + what no trade holds = the ledger's (or live fills') booked P&L. */
export type Tie = { mode: TradingMode; finished: DecimalText; inside_open: DecimalText; outside: DecimalText; ledger: DecimalText; since: string }

export type TradeRow = {
  run_id: string
  run_label: string
  /** paper or live: all its fills have one (9b E1) */
  mode: TradingMode
  number: number
  direction: 'long' | 'short'
  /** `entry`, `reverse` or `position_taken` */
  opened_by: string
  entry_decision: number
  entered_at: string
  entry_spot: DecimalText | null
  exited_at: string
  exit_spot: DecimalText | null
  exit_decision: number
  exit_reason: string
  exit_words: string
  /** max loss stopped the run (rule E4) */
  run_stopped: boolean
  lasted: { hours: number | null; minutes: number | null; trading_days: number | null }
  rolls: number
  hedges: number
  hedges_pnl: DecimalText
  points: DecimalText | null
  pnl: DecimalText
  /** its hedge is still held after it ended: its P&L is so far */
  hedge_still_held: boolean
}

export type OutsideRow = { run_id: string; run_label: string; mode: TradingMode; at: string; decision_id: number; kind: 'leftovers' | 'settlement'; pnl: DecimalText }

export type TradeDetail = {
  trade: {
    run_id: string
    run_label: string
    mode: TradingMode
    number: number
    direction: 'long' | 'short'
    opened_by: string
    entered_at: string
    entry_spot: DecimalText | null
    exited_at: string | null
    exit_spot: DecimalText | null
    exit_words: string | null
    booked: DecimalText
    hedges_pnl: DecimalText
  }
  steps: TradeStep[]
}

export type TradeStep = {
  kind: 'entry' | 'taken' | 'roll' | 'hedge' | 'exit' | 'other'
  /** hedges are numbered 1, 2, 3 in the trade */
  number: number | null
  decisions: number[]
  at: string
  until: string
  legs: TradeLeg[]
  spot: DecimalText | null
  /** an opening's margin (rule E6) */
  margin: DecimalText | null
  /** a live opening: the margin available at the broker when it was checked (9b E4) */
  margin_available: DecimalText | null
  /** an opening sent without a margin figure (rule Y2) */
  margin_not_known: boolean
  booked: DecimalText
}

export type TradeLeg = {
  contract: string
  side: FillSide
  lots: number | null
  order_lots: number[]
  units: number
  price: DecimalText
  quote: FillQuote
  booked: DecimalText
  decision_id: number
  /** it squares off a line the trade held: a buy here buys back */
  closes: boolean
  /** a live leg's orders in time order, each with the broker's numbers (9b E4) */
  orders: LegOrder[]
}

/** A live leg's order (9b E4): its type and price, try, and the broker's order and trade numbers. */
export type LegOrder = {
  order_type: 'limit' | 'market'
  limit_price: DecimalText | null
  /** the best ask (a buy) or bid (a sell) the limit came from */
  best_price: DecimalText | null
  /** how far the limit stood from it, in % */
  room_percent: DecimalText | null
  try_number: number
  tries_at_most: number
  broker_order_id: string | null
  /** the broker's executions of it in this leg */
  trade_numbers: string[]
}

export type RollLog = { account_id: string; from: Day; to: Day; runs: RunName[]; rows: RollRow[]; total: number; page: number; page_rows: number }

export type RollOutcome =
  | 'rolled'
  | 'rolled_at_next_message'
  | 'not_rolled_no_prices'
  | 'not_rolled_margin_short'
  | 'not_rolled_margin_not_checked'
  | 'squared_off_rolls_stopped'
  | 'not_completed'
  | 'under_way'

export type RollRow = {
  decision_id: number
  at: string
  run_id: string
  run_label: string
  /** the mode the roll was made in (9b E5) */
  mode: TradingMode
  trade: number | null
  direction: 'long' | 'short' | null
  from: RollSide | null
  to: RollSide | null
  lots: number | null
  units: number | null
  spot: DecimalText | null
  /** what made the decision: `timer` at the roll time, `message` at the run's next message */
  trigger: string | null
  outcome: RollOutcome
  detail: string | null
  missing: DecimalText | null
  /** a live roll not completed: the order that failed (9b E5) */
  failed_order: FailedOrder | null
}

/** "Not completed: an order failed" (9b E5): the order and what the broker said. */
export type FailedOrder = {
  leg: 'call' | 'put' | 'hedge'
  side: 'buy' | 'sell'
  broker_order_id: string | null
  /** `rejected`, `cancelled`, `not_found` or `not_sent` */
  state: string
  /** the broker's words, or why it was not sent */
  detail: string | null
  try_number: number
  tries_at_most: number
  /** it was closing the expiring legs: a failed close makes the run need attention, a failed opening pauses it (9a C6) */
  closing: boolean
}

export type RollSide = {
  expiry: Day
  strike: DecimalText
  call_price: DecimalText | null
  put_price: DecimalText | null
  /** what the closed legs booked (from) */
  booked: DecimalText | null
  chosen_call: DecimalText | null
  chosen_put: DecimalText | null
  difference: DecimalText | null
}

// ---- Logs and alerts, the bell, the Live log and Settings (brief ALG-8c, decision 0033): read-only, except the test
// alert, which only raises an alert.

/** An alert as it was raised (rule B1): `error` alerts are Urgent, `warning` ones Warnings (rule B3). */
export type KeptAlert = {
  notice_id: number
  at: string
  level: 'warning' | 'error'
  title: string
  text: string
  link: NoticeLink | null
  /** Settings' test alert (rule F3) */
  test: boolean
}

export type AlertsQuery = { level?: 'error' | 'warning'; page?: number }
export type AlertCounts = { all: number; urgent: number; warnings: number }
export type AlertsPage = { rows: KeptAlert[]; counts: AlertCounts; total: number; page: number; page_rows: number }
/** The bell (rule B2): the newest 20, how many came after the newest one this PC has shown, and whether one is urgent. */
export type BellSummary = { newest: KeptAlert[]; unseen: number; urgent: boolean }
export type TestAlert = { comes_at: string }

/** What started a decision (rule C1). */
export type DecisionTrigger = 'message' | 'kept_message' | 'timer' | 'owner' | 'start_up' | 'match'

export type DecisionsQuery = { day?: Day; runId?: string; showAll?: boolean; page?: number }

/** A message as received: what it said and when. */
export type ChainMessage = { decision_id: number; strategy: string; instrument: string; side: string; candle_time: string; received_at: string }

/** One decision of the day's list (rule C1), and the head of its chain. */
export type DecisionLine = {
  decision_id: number
  at: string
  trigger: DecisionTrigger
  /** the message's side, the timer that came due (`roll_time`), or your action (`stop`) */
  asked: string
  /** the message; for a decision at the open, the kept message it acted on (rule C3) */
  message: ChainMessage | null
  /** a message's own: `trade` or `no_action`; otherwise its run's action */
  action: string
  reason: string
  runs: RunDecisionLine[]
}

export type DecisionsPage = {
  day: Day
  rows: DecisionLine[]
  total: number
  nothing_to_do: number
  page: number
  page_rows: number
  /** when the first decision was made (the day picker starts there); null before any */
  first_at: string | null
}

/** A decision at the open that acted on a kept message (rule C3). */
export type OpenLink = { decision_id: number; at: string; run_label: string }

/** One decision's whole chain (rule C2), its steps in time order. A step's trace id is given only when it differs. */
export type DecisionChain = {
  line: DecisionLine
  trace_id: string
  decided_at_open: OpenLink[]
  steps: ChainStep[]
  audit: AuditRow[]
}

export type ChainStep =
  | ({ kind: 'message' } & MessageStep)
  | ({ kind: 'decided' } & DecidedStep)
  | ({ kind: 'plan' } & PlanStep)
  | ({ kind: 'orders' } & OrdersStep)
  | ({ kind: 'changed' } & ChangedStep)
  | ({ kind: 'alert' } & AlertStep)

export type MessageStep = {
  at: string
  message: ChainMessage
  handled_us: number | null
  /** the body as received, with the secret removed */
  body: string | null
  remote_addr: string | null
  /** the market was closed: kept for the 09:15 open */
  kept: boolean
  trace_id: string | null
}

export type DecidedStep = {
  at: string
  run_id: string
  label: string
  trigger: string
  held: string
  asked: string
  action: string
  reason: string
  latency_us: number | null
  trace_id: string | null
}

/** One candidate of the strike table (addendum D.4), as stored with the order plan. */
export type StrikeCandidate = {
  strike: DecimalText
  call: { price: DecimalText; at: string } | null
  put: { price: DecimalText; at: string } | null
  difference: DecimalText | null
  verdict: string
}

/** The strike table of an opening, or the hedge's level. */
export type StrikeTable =
  | { spot: DecimalText; atm: DecimalText; chosen: DecimalText | null; rows: StrikeCandidate[] }
  | { spot: DecimalText; level: DecimalText; strike: DecimalText }

export type PlanStep = {
  at: string
  run_id: string
  label: string
  operation: string
  /** open_legs, close_legs, buy_hedge, sell_hedge, close_lone_leg or close_leftovers */
  step: string
  what_for: string | null
  outcome: 'placed' | 'not_placed' | 'margin_short' | 'margin_not_checked'
  expiry: Day | null
  /** nearest, expiry_day or day_before_expiry */
  expiry_reason: string | null
  spot: DecimalText | null
  strike: DecimalText | null
  strike_table: StrikeTable | null
  margin_required: DecimalText | null
  margin_available: DecimalText | null
  margin_freed: DecimalText | null
  /** why nothing was sent, or why it was sent without the margin check (rule Y2) */
  margin_detail: string | null
  planned_orders: number
  /** from the run's decision to this plan: the wait for fresh prices and the margin check */
  prepared_ms: number | null
  trace_id: string | null
}

export type ChainOrder = {
  order_id: string | null
  sent_at: string | null
  contract: string
  side: 'buy' | 'sell'
  units: number
  lots: number | null
  child: number | null
  attempt: number | null
  latency_us: number | null
  filled_at: string | null
  price: DecimalText | null
  quote_at: string | null
  cancelled_at: string | null
  cancel_reason: string | null
  /** an expiry settlement: no order */
  settlement: boolean
  /** Check positions brought a live run's record to the broker's position (brief ALG-9 E5): no order */
  adjustment: boolean
  /** a live order's own facts (brief ALG-9 G1); `null` for a paper order */
  live: LiveOrderFacts | null
}

/** What a live order was and what the broker did with it (brief ALG-9 C4 to C8, C11, G1). */
export type LiveOrderFacts = {
  /** "R12-345": the order's unique identifier at the broker */
  tag: string
  order_type: 'limit' | 'market'
  limit_price: DecimalText | null
  /** the best ask (a buy) or bid (a sell) the limit was priced from */
  best_price: DecimalText | null
  /** "try 2 of 3" */
  try_number: number
  tries_at_most: number
  broker_order_id: string | null
  /** the order's last state */
  state: LiveOrderState
  /** the broker's reason for a rejection or cancel, or why the order was not sent */
  detail: string | null
  filled_lots: number
  /** from sending to the broker's answer */
  answered_us: number | null
  trades: LiveTrade[]
}

export type LiveOrderState =
  | 'sent'
  | 'answered'
  | 'open'
  | 'part_filled'
  | 'filled'
  | 'cancel_sent'
  | 'cancelled'
  | 'rejected'
  | 'not_sent'
  | 'outcome_unknown'
  | 'found'
  | 'not_found'

/** One of the broker's trades (fills) of a live order. */
export type LiveTrade = { trade_number: string; units: number; price: DecimalText; at: string }

export type OrdersStep = { at: string; run_id: string; label: string; what_for: string; rows: ChainOrder[]; trace_id: string | null }

export type ChangedStep = {
  at: string
  run_id: string
  label: string
  event: string
  words: string
  tone: 'ok' | 'warn' | 'error' | 'note'
  /** in words: "Long", "Reversing to Short" */
  state_before: string
  state_after: string
  /** as stored: `following`, `paused:margin_short`, `stopped:max_loss`; none before the run's first change */
  status_before: string | null
  status_after: string
  detail: string | null
  /** the title of the alert sent with this change */
  alert: string | null
  trace_id: string | null
}

export type AlertStep = { at: string; level: string; title: string; text: string }

/** Who wrote an audit entry: You, the app or TradingView. */
export type AuditActor = 'operator' | 'system' | 'tradingview'

/** The Audit log's kinds (rule E1). */
export type AuditKind = 'messages' | 'runs' | 'strategies' | 'accounts' | 'market_data' | 'alert_address' | 'app'

export type AuditQuery = { day?: Day; allDays?: boolean; who?: AuditActor; kind?: AuditKind; page?: number }

export type AuditRow = {
  audit_id: number
  at: string
  actor: AuditActor
  event: string
  /** what it was, in words; the event's name when it has none */
  words: string
  mode: TradingMode
  decision_id: number | null
  /** as written: names and values (before and after for a change) */
  details: Record<string, unknown> | null
}

export type WhoCounts = { all: number; operator: number; system: number; tradingview: number }

export type AuditPage = {
  day: Day | null
  rows: AuditRow[]
  counts: WhoCounts
  total: number
  page: number
  page_rows: number
  /** when the first entry was written (the day picker starts there); null before any */
  first_at: string | null
}

/** The App log's level filter (rule D1). */
export type LevelFilter = 'warnings_and_errors' | 'info_and_up' | 'everything'

export type LogQuery = { day?: Day; level?: LevelFilter; search?: string; before?: number }
export type LiveQuery = { day?: Day; after?: number; level?: LevelFilter; search?: string }

/** One field of a log line as written: its name and its value as JSON text. */
export type LogField = { name: string; value: string }

/** One line of the app log; one cut short (a power cut) is shown as it is, marked unreadable. */
export type LogLine = {
  /** where the line starts in its file */
  offset: number
  at: string | null
  /** TRACE, DEBUG, INFO, WARN or ERROR */
  level: string | null
  event: string | null
  message: string | null
  mode: string | null
  trace_id: string | null
  decision_id: number | null
  run_id: string | null
  /** every field, the fixed ones first */
  fields: LogField[]
  text: string
  unreadable: boolean
}

/** What a page that read the whole file found in it. */
export type WholeFile = { matched: number; warnings: number; errors: number }

export type LogPage = {
  day: Day | null
  /** the days with a file, newest first */
  days: Day[]
  file: string | null
  size: number
  lines: LogLine[]
  /** where "Older" goes on; none at the file's start */
  older: number | null
  whole: WholeFile | null
}

export type LivePage = { day: Day | null; lines: LogLine[]; cursor: number }
