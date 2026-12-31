// The engine's commands, called through the desktop shell (Tauri IPC). A failed command rejects with an EngineError
// carrying the engine's problem and trace id.
import { invoke } from '@tauri-apps/api/core'
import type {
  AccountsStatus,
  AlertsPage,
  AlertsQuery,
  AuditPage,
  AuditQuery,
  BellSummary,
  DecisionChain,
  DecisionsPage,
  DecisionsQuery,
  LivePage,
  LiveQuery,
  LoginMethod,
  LogPage,
  LogQuery,
  TestAlert,
  AlertAddressStatus,
  AlertAddressView,
  AppState,
  BrokerView,
  CheckReport,
  DashboardSnapshot,
  Exchange,
  InstrumentDetails,
  InstrumentsView,
  HistoryRow,
  InstrumentOptions,
  LogRow,
  MarketDataStatus,
  PresetName,
  PricesView,
  Problem,
  ReceivedDetail,
  ReceivedPage,
  ReceivedQuery,
  FillsPage,
  DayQuery,
  HistoryQuery,
  OrdersPage,
  PositionsCheck,
  RollLog,
  TradeDetail,
  TradeHistory,
  TradesPage,
  RunDetail,
  RunForm,
  RunPlan,
  RunsPublished,
  ScriptText,
  SessionLogRow,
  StrategiesView,
  TickersView,
} from './types'

export class EngineError extends Error {
  readonly problem: Problem
  constructor(problem: Problem) {
    super(problem.detail)
    this.name = 'EngineError'
    this.problem = problem
  }
}

const isProblem = (v: unknown): v is Problem =>
  !!v && typeof v === 'object' && typeof (v as Problem).detail === 'string' && typeof (v as Problem).code === 'string'

async function call<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  try {
    return await invoke<T>(command, args)
  } catch (e) {
    if (isProblem(e)) throw new EngineError(e)
    throw new Error(typeof e === 'string' ? e : 'The desktop shell did not answer.', { cause: e })
  }
}

export const engine = {
  appState: () => call<AppState>('app_state'),
  retryStartup: () => call<AppState>('retry_startup'),
  dashboard: () => call<DashboardSnapshot>('dashboard'),
  checkDatabaseNow: () => call<null>('check_database_now'),
  openLogFolder: () => call<null>('open_log_folder'),
  quit: () => call<null>('quit'),
  marketData: () => call<MarketDataStatus>('market_data_status'),
  /** "Test and connect": the key and secret go to the engine once; it keeps them only if the login works. */
  setUpMarketData: (provider: string, server: string, key: string, secret: string) =>
    call<MarketDataStatus>('market_data_set_up', { provider, server, key, secret }),
  connectMarketData: () => call<MarketDataStatus>('market_data_connect'),
  disconnectMarketData: () => call<MarketDataStatus>('market_data_disconnect'),
  reconnectMarketData: () => call<MarketDataStatus>('market_data_reconnect'),
  retryMarketDataNow: () => call<MarketDataStatus>('market_data_retry_now'),
  marketDataLog: () => call<LogRow[]>('market_data_log'),
  marketDataPrices: () => call<PricesView>('market_data_prices'),
  marketDataTickers: () => call<TickersView>('market_data_tickers'),
  /** Check now (rule H3): every Market Data check, run at once. */
  checkMarketData: () => call<CheckReport>('market_data_check'),
  instruments: () => call<InstrumentsView>('instruments'),
  instrumentDetails: (exchange: Exchange, name: string) => call<InstrumentDetails>('instrument_details', { exchange, name }),
  pickInstrument: (exchange: Exchange, name: string) => call<MarketDataStatus>('instrument_pick', { exchange, name }),
  unpickInstrument: (exchange: Exchange, name: string) => call<MarketDataStatus>('instrument_unpick', { exchange, name }),
  accounts: () => call<AccountsStatus>('accounts_status'),
  accountsHistory: () => call<HistoryRow[]>('accounts_history'),
  accountsLog: () => call<SessionLogRow[]>('accounts_log'),
  /** "Log in" in Add account: the key and secret go to the engine once; it keeps them only if the login works. */
  addAccount: (v: AccountForm) =>
    call<AccountsStatus>('account_add', {
      provider: v.provider,
      name: v.name,
      server: v.server,
      apiVersion: v.apiVersion,
      loginMethod: v.loginMethod,
      logInByItself: v.logInByItself,
      key: v.key,
      secret: v.secret,
      returnUrl: v.returnUrl,
    }),
  logInAccount: (accountId: string) => call<AccountsStatus>('account_log_in', { accountId }),
  linkAccountAgain: (accountId: string, v: AccountForm) =>
    call<AccountsStatus>('account_link_again', {
      accountId,
      server: v.server,
      apiVersion: v.apiVersion,
      loginMethod: v.loginMethod,
      logInByItself: v.logInByItself,
      key: v.key,
      secret: v.secret,
      returnUrl: v.returnUrl,
    }),
  /** An empty key or secret keeps the saved one; an empty API version sends none; `algo` is the Live trading section (brief ALG-9 D1). */
  editAccount: (accountId: string, v: AccountForm, algo?: AlgoForm) =>
    call<AccountsStatus>('account_edit', {
      accountId,
      name: v.name,
      server: v.server,
      apiVersion: v.apiVersion,
      loginMethod: v.loginMethod,
      logInByItself: v.logInByItself,
      key: v.key,
      secret: v.secret,
      returnUrl: v.returnUrl,
      algo: algo ?? null,
    }),
  cancelLogin: (loginId: string) => call<AccountsStatus>('account_cancel_login', { loginId }),
  showLoginWindow: (loginId: string) => call<null>('account_show_login_window', { loginId }),
  pickClient: (loginId: string, clientCode: string) => call<AccountsStatus>('account_pick_client', { loginId, clientCode }),
  logOutAccount: (accountId: string) => call<AccountsStatus>('account_log_out', { accountId }),
  unlinkAccount: (accountId: string) => call<AccountsStatus>('account_unlink', { accountId }),
  /** The Interactive API screen's view of an account; each call keeps its reads going for 15 s (rules C2 and C3). */
  interactiveView: (accountId: string) => call<BrokerView>('interactive_view', { accountId }),
  /** One account's session log, any day, newest first (rule C6). */
  accountLog: (accountId: string) => call<SessionLogRow[]>('account_log', { accountId }),
  /** "Check margin" (rule C2): resolves once the read has ended. */
  checkMargin: (accountId: string) => call<null>('account_check_margin', { accountId }),
  /** "Try now" after a failed read: the margin, order book and positions, read at once. */
  refreshNow: (accountId: string) => call<null>('account_refresh_now', { accountId }),
  /** The Strategies screen (brief ALG-7 part 7a). */
  strategies: () => call<StrategiesView>('strategies_view'),
  /** The instruments Add alert offers: the latest instrument list's (rule D2). */
  strategyInstruments: () => call<InstrumentOptions>('strategy_instruments'),
  /** Add strategy (rules A5-A10): answers the new strategy's id; the engine makes its secret code. */
  addStrategy: (form: StrategyForm) => call<string>('strategy_add', { form }),
  /** Edit (rules A7-A9): the name stays. */
  editStrategy: (strategyId: string, form: StrategySettings) => call<null>('strategy_edit', { strategyId, form }),
  retireStrategy: (strategyId: string) => call<null>('strategy_retire', { strategyId }),
  useStrategyAgain: (strategyId: string) => call<null>('strategy_use_again', { strategyId }),
  /** New code (rule A10): the old code stops working at once. */
  newSecretCode: (strategyId: string) => call<null>('strategy_new_code', { strategyId }),
  /** The engine puts the strategy's secret code on the clipboard; the window never holds it. */
  copySecretCode: (strategyId: string) => call<null>('strategy_copy_secret', { strategyId }),
  /** Add alert (rule D2): answers the new row's id. */
  addAlertRow: (strategyId: string, exchange: Exchange, instrument: string) => call<string>('strategy_alert_add', { strategyId, exchange, instrument }),
  /** Remove (rule D5): the row's records stay. */
  removeAlertRow: (strategyId: string, alertRowId: string) => call<null>('strategy_alert_remove', { strategyId, alertRowId }),
  /** Add script copy (rule E3): answers the new copy's id. */
  addScriptCopy: (strategyId: string, form: ScriptForm) => call<string>('strategy_script_add', { strategyId, form }),
  /** One script copy with its text (View). */
  scriptCopy: (scriptId: string) => call<ScriptText>('strategy_script', { scriptId }),
  /** The alert address in short (brief ALG-7 part 7b): the TradingView light, the Dashboard signal, the status bar. */
  alertAddressStatus: () => call<AlertAddressStatus>('alert_address_status'),
  /** The TradingView alerts screen's Setup tab. */
  alertAddress: () => call<AlertAddressView>('alert_address_view'),
  /** Save in steps 1 and 2 (rules F1, F3): a new port is taken before anything is saved. */
  saveAlertAddress: (domain: string, port: number) => call<null>('alert_address_save', { form: { domain, port } }),
  /** Save in Edit allowed senders (rule F5). */
  saveSenders: (senders: string[]) => call<null>('alert_address_save_senders', { form: { senders } }),
  /** Get certificate (rule F4): one try per press; `agreed` counts only before the Let's Encrypt account exists. */
  getCertificate: (agreed: boolean) => call<null>('alert_address_get_certificate', { form: { agreed } }),
  /** Opens the Subscriber Agreement in the computer's browser (the engine knows its address). */
  openSubscriberAgreement: () => call<null>('alert_address_open_terms'),
  /** Renew now (rule F8). */
  renewCertificate: () => call<null>('alert_address_renew_now'),
  /** Cancel while a certificate is being got. */
  cancelCertificate: () => call<null>('alert_address_cancel'),
  /** Check again: the domain looked up again, a port that could not be taken tried again (rule F3). */
  checkAlertAddress: () => call<null>('alert_address_check_again'),
  /** The Received tab: today's messages, newest first, a page at a time, with the day's counts. */
  received: (query: ReceivedQuery) => call<ReceivedPage>('received', { query }),
  /** One message: its checks up to the one that decided, and its body without the secret code. */
  receivedDetail: (receiptId: string) => call<ReceivedDetail>('received_detail', { receiptId }),
  /** Every run's card, the paper ledgers, the day's schedule and the Stop new orders switch (brief ALG-8 part 8a). */
  runs: () => call<RunsPublished>('runs_snapshot'),
  /** One run with its event log (rule I5). */
  runDetail: (runId: string) => call<RunDetail>('run_detail', { runId }),
  /** New strategy run's panel for the form as it stands: what the run will do and what it waits for. */
  runPlan: (form: RunForm) => call<RunPlan>('run_plan', { form }),
  /** Start run, after the window has asked (PICK 38): answers the new run's id. */
  startRun: (form: RunForm) => call<string>('run_start', { form }),
  /** Modify's Save and restart (rule F2): the run squares off, then starts again with the new settings. */
  modifyRun: (runId: string, form: RunForm) => call<null>('run_modify', { runId, form }),
  pauseRun: (runId: string) => call<null>('run_pause', { runId }),
  resumeRun: (runId: string) => call<null>('run_resume', { runId }),
  /** Stop & square off (rule F3), after the window has asked. */
  stopRun: (runId: string) => call<null>('run_stop', { runId }),
  /** Check positions (rule F4): what the paper ledger holds for the run; for a live run, the broker too (brief ALG-9 E5). */
  checkPositions: (runId: string) => call<PositionsCheck>('run_check_positions', { runId }),
  takePosition: (runId: string) => call<null>('run_take_position', { runId }),
  squareOffLeftovers: (runId: string) => call<null>('run_square_off_leftovers', { runId }),
  /** The header's Live switch (brief ALG-9 A1 to A3): on only once LIVE is typed; off only while no run is Live. */
  turnOnLive: (typed: string) => call<null>('live_turn_on', { typed }),
  turnOffLive: () => call<null>('live_turn_off'),
  /** Stop new orders (rule F5), with the choice for the hedge buys and the rolls. */
  stopNewOrders: (hedgeBuysRun: boolean, rollsRun: boolean) => call<null>('new_orders_stop', { hedgeBuysRun, rollsRun }),
  allowNewOrders: () => call<null>('new_orders_allow'),
  /** Square off everything (rule F6): only while new orders are stopped. */
  squareOffEverything: () => call<null>('square_off_everything'),
  /** Set paper money (rule E9): whole rupees as typed. */
  setPaperMoney: (accountId: string, money: string) => call<null>('paper_money_set', { accountId, money }),
  /** Start a new paper period (rule E9): only while nothing is open on the account. */
  newPaperPeriod: (accountId: string, money: string) => call<null>('paper_new_period', { accountId, money }),
  /** The simulated fills of the account's paper period in use, newest first. */
  paperFills: (accountId: string) => call<FillsPage>('paper_fills', { accountId }),
  // The records screens (brief ALG-8b): read-only.
  orders: (query: DayQuery) => call<OrdersPage>('records_orders', { query }),
  trades: (query: DayQuery) => call<TradesPage>('records_trades', { query }),
  tradeHistory: (query: HistoryQuery) => call<TradeHistory>('records_trade_history', { query }),
  tradeDetail: (accountId: string, runId: string, number: number) => call<TradeDetail>('records_trade_detail', { accountId, runId, number }),
  rollLog: (query: HistoryQuery) => call<RollLog>('records_roll_log', { query }),
  // Logs and alerts, the bell, the Live log and Settings (brief ALG-8c): read-only, except the test alert.
  /** The bell: the newest 20 alerts, and how many came after the newest one this PC has shown (rule B2). */
  alertsBell: (seenThrough: number | null) => call<BellSummary>('alerts_bell', { seenThrough }),
  alerts: (query: AlertsQuery) => call<AlertsPage>('alerts_page', { query }),
  /** Try an alert (rule F3): a test alert comes 5 seconds later. */
  tryAlert: () => call<TestAlert>('alerts_try'),
  decisions: (query: DecisionsQuery) => call<DecisionsPage>('event_log_decisions', { query }),
  /** One decision's whole chain; an unknown number is refused with "No decision D-9999." */
  chain: (decisionId: number) => call<DecisionChain>('event_log_chain', { decisionId }),
  appLog: (query: LogQuery) => call<LogPage>('app_log_page', { query }),
  /** The Live log: the lines written since `after` (rule D2). */
  liveLog: (query: LiveQuery) => call<LivePage>('app_log_live', { query }),
  audit: (query: AuditQuery) => call<AuditPage>('audit_log_page', { query }),
}

/** The Add, Edit and Link again dialogs' fields; `apiVersion` is what the login sends, empty for none (brief ALG-12);
 * `loginMethod` is "Log in with" (brief ALG-13 W1), and the return URL is read only for the broker's page (W5). */
export type AccountForm = {
  provider: string
  name: string
  server: string
  apiVersion: string
  loginMethod: LoginMethod
  /** "Log in by itself" (brief ALG-25 J11); without effect while the broker's page is picked */
  logInByItself: boolean
  key: string
  secret: string
  returnUrl: string
}

/** Edit's Live trading section (brief ALG-9 D1): the algo ID and category the broker gave, or "not needed". */
export type AlgoForm = { id: string; category: string; notNeeded: boolean }

/** Edit's fields (rules A7-A9), as the engine reads them. */
export type StrategySettings = {
  candle_minutes: number
  sends_long: boolean
  sends_short: boolean
  sends_flat: boolean
  alert_after_secs: number
  square_off_after_secs: number
}

/** Add strategy's fields (rules A5-A9). */
export type StrategyForm = StrategySettings & { preset: PresetName; name: string }

/** Add script copy's fields (rule E3). */
export type ScriptForm = { version: string; text: string; file_name: string | null; values: { name: string; value: string }[] }
