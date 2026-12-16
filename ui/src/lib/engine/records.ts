// The records screens' data (brief ALG-8b): Orders, Trades, Trade history and the roll log of the header's client
// account, read when a screen shows them and read again shortly after the engine writes a record (an order, a fill, a
// cancel, an order intent or a trade mark: the "records" event), once per burst. Price ticks do not read them again:
// Positions and the open trades' P&L follow the runs' cards. While a new read is under way, the last rows stay.
import { keepPreviousData, useQuery, type QueryClient } from '@tanstack/react-query'
import { engine } from './api'
import { useAppState } from './app'
import type { DayQuery, HistoryQuery } from './types'

export const RECORDS_KEY = ['engine', 'records'] as const

/** Orders go out in bursts (a reverse sends eight, each fills): one read after the burst. */
const AFTER_WRITE_MS = 300

const useRunning = () => useAppState()?.state === 'running'

const options = { staleTime: Infinity, retry: false, placeholderData: keepPreviousData } as const

export function useOrders(query: DayQuery | null) {
  return useQuery({ queryKey: [...RECORDS_KEY, 'orders', query], queryFn: () => engine.orders(query!), enabled: useRunning() && query !== null, ...options })
}

export function useTrades(query: DayQuery | null) {
  return useQuery({ queryKey: [...RECORDS_KEY, 'trades', query], queryFn: () => engine.trades(query!), enabled: useRunning() && query !== null, ...options })
}

export function useTradeHistory(query: HistoryQuery | null) {
  return useQuery({
    queryKey: [...RECORDS_KEY, 'history', query],
    queryFn: () => engine.tradeHistory(query!),
    enabled: useRunning() && query !== null,
    ...options,
  })
}

/** What made one trade's P&L (rule E6), while it is open on screen. */
export function useTradeDetail(accountId: string | null, picked: { runId: string; number: number } | null) {
  return useQuery({
    queryKey: [...RECORDS_KEY, 'detail', accountId, picked],
    queryFn: () => engine.tradeDetail(accountId!, picked!.runId, picked!.number),
    enabled: useRunning() && accountId !== null && picked !== null,
    staleTime: Infinity,
    retry: false,
  })
}

export function useRollLog(query: HistoryQuery | null) {
  return useQuery({ queryKey: [...RECORDS_KEY, 'rolls', query], queryFn: () => engine.rollLog(query!), enabled: useRunning() && query !== null, ...options })
}

let pending: ReturnType<typeof setTimeout> | null = null

/** The engine wrote a record: the records on screen are read again after the burst. */
export function recordsWritten(qc: QueryClient) {
  if (pending !== null) return
  pending = setTimeout(() => {
    pending = null
    void qc.invalidateQueries({ queryKey: RECORDS_KEY })
  }, AFTER_WRITE_MS)
}

/** After a missed event or the database's return: every record on screen is read again. */
export function reloadRecords(qc: QueryClient) {
  void qc.invalidateQueries({ queryKey: RECORDS_KEY })
}
