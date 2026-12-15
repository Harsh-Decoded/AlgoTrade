// The engine's commands, called through the desktop shell (Tauri IPC). A failed command rejects with an EngineError
// carrying the engine's problem and trace id.
import { invoke } from '@tauri-apps/api/core'
import type {
  AppState,
  CheckReport,
  DashboardSnapshot,
  Exchange,
  InstrumentDetails,
  InstrumentsView,
  LogRow,
  MarketDataStatus,
  PricesView,
  Problem,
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
}
