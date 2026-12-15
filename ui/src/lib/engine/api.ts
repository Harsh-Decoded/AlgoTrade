// The engine's commands, called through the desktop shell (Tauri IPC). A failed command rejects with an EngineError
// carrying the engine's problem and trace id.
import { invoke } from '@tauri-apps/api/core'
import type {
  AccountsStatus,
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
    call<AccountsStatus>('account_add', { provider: v.provider, name: v.name, server: v.server, key: v.key, secret: v.secret, returnUrl: v.returnUrl }),
  logInAccount: (accountId: string) => call<AccountsStatus>('account_log_in', { accountId }),
  linkAccountAgain: (accountId: string, v: AccountForm) =>
    call<AccountsStatus>('account_link_again', { accountId, server: v.server, key: v.key, secret: v.secret, returnUrl: v.returnUrl }),
  /** An empty key or secret keeps the saved one. */
  editAccount: (accountId: string, v: AccountForm) =>
    call<AccountsStatus>('account_edit', { accountId, name: v.name, server: v.server, key: v.key, secret: v.secret, returnUrl: v.returnUrl }),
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
}

/** The Add, Edit and Link again dialogs' fields. */
export type AccountForm = { provider: string; name: string; server: string; key: string; secret: string; returnUrl: string }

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
