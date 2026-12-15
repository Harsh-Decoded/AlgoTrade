// The Received tab's data (brief ALG-7 part 7b): today's messages, newest first, a page of 100 at a time with "Show
// more", for the filter and search shown; and one message's details. Read while the TradingView alerts screen is open,
// again shortly after messages arrive (they come in bursts at each candle's end: one read after the burst), and after a
// missed event. A details sheet reads its message once: a stored message does not change.
import { keepPreviousData, useInfiniteQuery, useQuery, type QueryClient } from '@tanstack/react-query'
import { engine } from './api'
import { useAppState } from './app'
import type { ReceivedCursor, ReceivedPage, ResultFilter } from './types'

export const RECEIVED_KEY = ['engine', 'received'] as const
export const receivedDetailKey = (receiptId: string) => ['engine', 'received-detail', receiptId] as const

/** Messages come in bursts at each candle's end. */
const AFTER_MESSAGES_MS = 400

const useRunning = () => useAppState()?.state === 'running'

/** Where the page after this one starts: after its last row, when more follow. */
export function nextCursor(page: ReceivedPage): ReceivedCursor | null {
  const last = page.rows[page.rows.length - 1]
  return page.more && last ? { received_at: last.received_at, receipt_id: last.receipt_id } : null
}

/**
 * Today's messages for the filter and search; `pages` hold them in order, newest first. While another filter or search
 * is read, the rows shown stay (and the day's counts with them) instead of a blank list.
 */
export function useReceived(filter: ResultFilter, search: string) {
  return useInfiniteQuery({
    queryKey: [...RECEIVED_KEY, filter, search],
    queryFn: ({ pageParam }) => engine.received({ filter, search, after: pageParam }),
    initialPageParam: null as ReceivedCursor | null,
    getNextPageParam: (page) => nextCursor(page),
    placeholderData: keepPreviousData,
    enabled: useRunning(),
    staleTime: Infinity,
    retry: false,
  })
}

/** One message's details. */
export function useReceivedDetail(receiptId: string | null) {
  return useQuery({
    queryKey: receivedDetailKey(receiptId ?? ''),
    queryFn: () => engine.receivedDetail(receiptId!),
    enabled: useRunning() && receiptId !== null,
    staleTime: Infinity,
    retry: false,
  })
}

/** Read the list again (every filter and search shown); nothing is read while the screen is closed. */
export function reloadReceived(qc: QueryClient) {
  void qc.invalidateQueries({ queryKey: RECEIVED_KEY })
}

let pending: ReturnType<typeof setTimeout> | null = null

/** A message arrived: read the list again once the burst it belongs to is over. */
export function receivedAfterMessage(qc: QueryClient) {
  if (pending !== null) return
  pending = setTimeout(() => {
    pending = null
    reloadReceived(qc)
  }, AFTER_MESSAGES_MS)
}
