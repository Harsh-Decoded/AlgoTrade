// The data of Logs and alerts, the bell and the Live log (brief ALG-8c). The bell and the Alerts tab are read once and
// again when the engine says an alert was kept (`notice_kept`). The Event log and the Audit log are read when shown
// and again shortly after a decision or a written record (an order, a fill: they come in bursts), once per burst. The
// App log reads the log file when it is shown or its filters change (the Live log drawer follows the file). While a new
// read is under way, the last rows stay. The newest alert this PC has shown is remembered here (rule B2).
import { keepPreviousData, useQuery, type QueryClient } from '@tanstack/react-query'
import { usePref } from '../prefs'
import { engine } from './api'
import { useAppState } from './app'
import type { AlertsQuery, AuditQuery, DecisionsQuery, KeptAlert, LogQuery } from './types'

export const ALERTS_KEY = ['engine', 'alerts'] as const
export const EVENT_LOG_KEY = ['engine', 'event-log'] as const
export const AUDIT_KEY = ['engine', 'audit'] as const
export const APP_LOG_KEY = ['engine', 'app-log'] as const

/** Decisions, orders and fills come in bursts (a reverse sends eight orders, each fills): one read after the burst. */
const AFTER_WRITE_MS = 300

const useRunning = () => useAppState()?.state === 'running'

/** Read when shown (each time), kept while a new read is under way. */
const shown = { staleTime: 0, retry: false, placeholderData: keepPreviousData } as const

const isSeen = (v: unknown): v is number | null => v === null || (typeof v === 'number' && Number.isSafeInteger(v))

/** The newest alert the bell has shown on this PC (rule B2): opening the bell marks every alert up to it seen. */
export function useSeenThrough(): [number | null, (alerts: KeptAlert[]) => void] {
  const [seen, write] = usePref<number | null>('alerts.seen_through', null, isSeen)
  const markSeen = (alerts: KeptAlert[]) => {
    const newest = alerts.reduce<number | null>((max, a) => (max === null || a.notice_id > max ? a.notice_id : max), null)
    if (newest !== null && (seen === null || newest > seen)) write(newest)
  }
  return [seen, markSeen]
}

export function useBell(seenThrough: number | null) {
  return useQuery({
    queryKey: [...ALERTS_KEY, 'bell', seenThrough],
    queryFn: () => engine.alertsBell(seenThrough),
    enabled: useRunning(),
    staleTime: Infinity,
    retry: false,
    placeholderData: keepPreviousData,
  })
}

export function useAlerts(query: AlertsQuery) {
  return useQuery({ queryKey: [...ALERTS_KEY, 'page', query], queryFn: () => engine.alerts(query), enabled: useRunning(), staleTime: Infinity, retry: false, placeholderData: keepPreviousData })
}

export function useDecisions(query: DecisionsQuery | null) {
  return useQuery({ queryKey: [...EVENT_LOG_KEY, 'list', query], queryFn: () => engine.decisions(query!), enabled: useRunning() && query !== null, ...shown })
}

/** One decision's chain, while it is picked. */
export function useChain(decisionId: number | null) {
  return useQuery({
    queryKey: [...EVENT_LOG_KEY, 'chain', decisionId],
    queryFn: () => engine.chain(decisionId!),
    enabled: useRunning() && decisionId !== null,
    staleTime: 0,
    retry: false,
  })
}

/** The Audit log's page, while its tab is shown (null otherwise). */
export function useAudit(query: AuditQuery | null) {
  return useQuery({ queryKey: [...AUDIT_KEY, query], queryFn: () => engine.audit(query!), enabled: useRunning() && query !== null, ...shown })
}

/** A page of the app log, while its tab is shown (null otherwise): read from the file, so it works while the database is not reachable. */
export function useAppLog(query: LogQuery | null) {
  return useQuery({ queryKey: [...APP_LOG_KEY, query], queryFn: () => engine.appLog(query!), enabled: useRunning() && query !== null, ...shown })
}

/** An alert was kept: the bell and the Alerts tab read again. */
export function alertKept(qc: QueryClient) {
  void qc.invalidateQueries({ queryKey: ALERTS_KEY })
}

let pending: ReturnType<typeof setTimeout> | null = null

/** A decision or a record was written: the Event log and the Audit log on screen read again after the burst. */
export function decisionsWritten(qc: QueryClient) {
  if (pending !== null) return
  pending = setTimeout(() => {
    pending = null
    void qc.invalidateQueries({ queryKey: EVENT_LOG_KEY })
    void qc.invalidateQueries({ queryKey: AUDIT_KEY })
  }, AFTER_WRITE_MS)
}

/** After a missed event or the database's return: everything on screen is read again. */
export function reloadLogs(qc: QueryClient) {
  void qc.invalidateQueries({ queryKey: ALERTS_KEY })
  void qc.invalidateQueries({ queryKey: EVENT_LOG_KEY })
  void qc.invalidateQueries({ queryKey: AUDIT_KEY })
}
