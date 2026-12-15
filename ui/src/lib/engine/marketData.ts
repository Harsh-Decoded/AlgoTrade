// Market Data and the Instruments screen's data (brief ALG-5 parts 5b and 5c): the service's status, today's
// connection log, the Instruments view, one instrument's details, the price cards and the header's tickers. The
// status, log and Instruments view are read once the engine runs, then kept current by engine events
// (lib/engine/live.ts): the status arrives whole with every change, a log line is added on top, and the Instruments
// view is read again when the list, the picks or the status change. Prices change many times a second, so the price
// cards and tickers are read again every second while they are shown.
import { useQuery, type QueryClient } from '@tanstack/react-query'
import { engine } from './api'
import { useAppState } from './app'
import type { Exchange, LogRow, MarketDataStatus, PricesView, TickersView } from './types'

export const MARKET_DATA_KEY = ['engine', 'market-data'] as const
export const MARKET_DATA_LOG_KEY = ['engine', 'market-data-log'] as const
/** The Instruments view; every instrument's details sit under it, so one invalidation reaches both. */
export const INSTRUMENTS_KEY = ['engine', 'instruments'] as const
export const instrumentDetailsKey = (exchange: Exchange, name: string) => [...INSTRUMENTS_KEY, exchange, name] as const
export const PRICES_KEY = ['engine', 'market-data-prices'] as const
export const TICKERS_KEY = ['engine', 'market-data-tickers'] as const

/** Log lines kept in the window, as many as the engine sends at most. */
const LOG_ROWS = 500
/** The spot column of the Instruments table is read again this often while the page is open. */
const INSTRUMENTS_REFRESH_MS = 10_000
/** The price cards and the header's tickers are read again this often while shown. */
const PRICES_REFRESH_MS = 1_000

const useRunning = () => useAppState()?.state === 'running'

/** The Market Data status (or a part of it); undefined until it has loaded. */
export function useMarketData<T = MarketDataStatus>(select?: (s: MarketDataStatus) => T) {
  return useQuery({
    queryKey: MARKET_DATA_KEY,
    queryFn: async ({ client }) => newerStatus(client.getQueryData<MarketDataStatus>(MARKET_DATA_KEY), await engine.marketData()),
    enabled: useRunning(),
    staleTime: Infinity,
    retry: false,
    select,
  })
}

/** Today's connection log, newest first. */
export function useMarketDataLog() {
  return useQuery({ queryKey: MARKET_DATA_LOG_KEY, queryFn: () => engine.marketDataLog(), enabled: useRunning(), staleTime: Infinity, retry: false })
}

/** Whether Market Data is set up, so there can be prices to read. */
const useSetUp = () => useMarketData((s) => s.connection.state !== 'not_set_up' && s.connection.state !== 'no_key_store').data ?? false

/** The Market Data screen's price cards; read every second while the page is open and Market Data is set up. */
export function usePrices() {
  const setUp = useSetUp()
  return useQuery<PricesView>({
    queryKey: PRICES_KEY,
    queryFn: () => engine.marketDataPrices(),
    enabled: useRunning() && setUp,
    refetchInterval: PRICES_REFRESH_MS,
    retry: false,
  })
}

/** The header's tickers (NIFTY 50 and SENSEX); read every second while Market Data is set up. */
export function useTickers<T = TickersView>(select?: (t: TickersView) => T) {
  const setUp = useSetUp()
  return useQuery({
    queryKey: TICKERS_KEY,
    queryFn: () => engine.marketDataTickers(),
    enabled: useRunning() && setUp,
    refetchInterval: PRICES_REFRESH_MS,
    retry: false,
    select,
  })
}

export function useInstruments() {
  return useQuery({
    queryKey: INSTRUMENTS_KEY,
    queryFn: () => engine.instruments(),
    enabled: useRunning(),
    refetchInterval: INSTRUMENTS_REFRESH_MS,
    retry: false,
  })
}

export function useInstrumentDetails(selected: { exchange: Exchange; name: string } | null) {
  return useQuery({
    queryKey: selected ? instrumentDetailsKey(selected.exchange, selected.name) : [...INSTRUMENTS_KEY, 'none'],
    queryFn: () => engine.instrumentDetails(selected!.exchange, selected!.name),
    enabled: useRunning() && !!selected,
    retry: false,
  })
}

/** The log with a new line on top; the same line twice changes nothing. */
export function withLogRow(rows: LogRow[], row: LogRow): LogRow[] {
  if (rows.some((r) => r.event_id === row.event_id)) return rows
  return [row, ...rows].slice(0, LOG_ROWS)
}

/**
 * The newer of the status on screen and one that just arrived. A command's answer leaves the engine before a later
 * change's event but can reach the window after it, so the higher revision wins; the same revision is the same status.
 */
export function newerStatus(shown: MarketDataStatus | undefined, arrived: MarketDataStatus): MarketDataStatus {
  return shown && shown.revision >= arrived.revision ? shown : arrived
}

/** A status from the engine (an event or a command's answer): shown when it is newer, and then the Instruments view (which shows picks and subscriptions) is read again. */
export function acceptStatus(qc: QueryClient, status: MarketDataStatus) {
  const shown = qc.getQueryData<MarketDataStatus>(MARKET_DATA_KEY)
  if (newerStatus(shown, status) === shown) return
  qc.setQueryData(MARKET_DATA_KEY, status)
  void qc.invalidateQueries({ queryKey: INSTRUMENTS_KEY })
}

export function acceptLogRow(qc: QueryClient, row: LogRow) {
  const rows = qc.getQueryData<LogRow[]>(MARKET_DATA_LOG_KEY)
  if (rows) qc.setQueryData(MARKET_DATA_LOG_KEY, withLogRow(rows, row))
}

/** After a missed event: everything Market Data shows is read again. */
export function reloadMarketData(qc: QueryClient) {
  void qc.invalidateQueries({ queryKey: MARKET_DATA_KEY })
  void qc.invalidateQueries({ queryKey: MARKET_DATA_LOG_KEY })
  void qc.invalidateQueries({ queryKey: INSTRUMENTS_KEY })
}
