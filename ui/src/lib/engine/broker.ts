// The account at the broker (brief ALG-6 part 6b, rules C1-C6): the Interactive API screen's view of the picked
// account and that account's session log. The screen asks for the view every 5 s while it shows it; each ask keeps the
// engine's reads going (the margin every 15 s, the order book and positions every 10 s), and a read that ends asks
// again at once (lib/engine/live.ts). Leaving the screen stops the asks, so the engine's reads stop 15 s later. The
// latest margin read, or a read that failed, also goes to the status bar.
import { useQuery, type QueryClient } from '@tanstack/react-query'
import { createStore, useStore } from '../store'
import { withSessionRow } from './accounts'
import { engine } from './api'
import { useAppState } from './app'
import type { BrokerReadEvent, SessionLogRow } from './types'

/** Every account's view sits under it, so one invalidation reaches them all. */
export const BROKER_VIEW_KEY = ['engine', 'broker-view'] as const
export const brokerViewKey = (accountId: string | null) => [...BROKER_VIEW_KEY, accountId] as const
export const ACCOUNT_LOG_KEY = ['engine', 'account-log'] as const
export const accountLogKey = (accountId: string | null) => [...ACCOUNT_LOG_KEY, accountId] as const

/** How often the screen asks for the view: well inside the 15 s each ask keeps the engine's reads going. */
export const VIEW_EVERY_MS = 5_000

const useRunning = () => useAppState()?.state === 'running'

/** The Interactive API screen's view of an account, asked for every 5 s while the screen shows it. */
export function useBrokerView(accountId: string | null) {
  return useQuery({
    queryKey: brokerViewKey(accountId),
    queryFn: () => engine.interactiveView(accountId ?? ''),
    enabled: useRunning() && !!accountId,
    refetchInterval: VIEW_EVERY_MS,
    retry: false,
  })
}

/** One account's session log, any day, newest first; new lines arrive with the engine's events. */
export function useAccountLog(accountId: string | null) {
  return useQuery({
    queryKey: accountLogKey(accountId),
    queryFn: () => engine.accountLog(accountId ?? ''),
    enabled: useRunning() && !!accountId,
    staleTime: Infinity,
    retry: false,
  })
}

/** A session log line from the engine goes on top of its account's log, when that log is on screen. */
export function acceptAccountLogRow(qc: QueryClient, row: SessionLogRow) {
  if (!row.account_id) return
  const key = accountLogKey(row.account_id)
  const rows = qc.getQueryData<SessionLogRow[]>(key)
  if (rows) qc.setQueryData(key, withSessionRow(rows, row))
}

const latest = createStore<BrokerReadEvent | null>(null)

/** A read at the broker ended: its account's view is asked for again, and the status bar may show it. */
export function acceptBrokerRead(qc: QueryClient, read: BrokerReadEvent) {
  void qc.invalidateQueries({ queryKey: brokerViewKey(read.account_id) })
  if (read.failed !== null || (read.read === 'margin' && read.margin_available !== null)) latest.set(read)
}

/** The status bar's broker read: the latest margin read that worked, or the latest read that failed. */
export function useLatestBrokerRead(): BrokerReadEvent | null {
  return useStore(latest)
}

/** After a missed event: the views and session logs on screen are read again. */
export function reloadBroker(qc: QueryClient) {
  void qc.invalidateQueries({ queryKey: BROKER_VIEW_KEY })
  void qc.invalidateQueries({ queryKey: ACCOUNT_LOG_KEY })
}
