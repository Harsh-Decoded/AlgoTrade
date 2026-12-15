// The engine's commands, called through the desktop shell (Tauri IPC). A failed command rejects with an EngineError
// carrying the engine's problem and trace id.
import { invoke } from '@tauri-apps/api/core'
import type {
  AccountsStatus,
  AppState,
  BrokerView,
  CheckReport,
  DashboardSnapshot,
  Exchange,
  InstrumentDetails,
  InstrumentsView,
  HistoryRow,
  LogRow,
  MarketDataStatus,
  PricesView,
  Problem,
  SessionLogRow,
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
}

/** The Add, Edit and Link again dialogs' fields. */
export type AccountForm = { provider: string; name: string; server: string; key: string; secret: string; returnUrl: string }
