// The Dashboard's data: one snapshot from the engine, then kept current by engine events (lib/engine/live.ts) without
// asking again. Pure helpers, unit-tested.
import { queryOptions, useQuery } from '@tanstack/react-query'
import { toMs } from '../format'
import { engine } from './api'
import { useAppState } from './app'
import type { DashboardSnapshot, DecisionSummary, ReceiptRow } from './types'

const DAY_MS = 86_400_000

export const DASHBOARD_KEY = ['engine', 'dashboard'] as const

export const dashboardQuery = (enabled: boolean) =>
  queryOptions({
    queryKey: DASHBOARD_KEY,
    queryFn: () => engine.dashboard(),
    enabled,
    // events keep it current; it is read again only when an event may have been missed
    staleTime: Infinity,
    retry: false,
  })

/** Receipts that arrived while the window was open (they flash once); the newest 200 are kept. */
const arrived = new Set<string>()

export function markArrived(receiptId: string) {
  arrived.add(receiptId)
  if (arrived.size > 200) arrived.delete(arrived.values().next().value!)
}

export const hasArrived = (receiptId: string) => arrived.has(receiptId)

/** The Dashboard snapshot (read once the engine runs), or a part of it; undefined until it has loaded. */
export function useDashboard<T = DashboardSnapshot>(select?: (d: DashboardSnapshot) => T) {
  const running = useAppState()?.state === 'running'
  return useQuery({ ...dashboardQuery(running), select })
}

/**
 * The snapshot with a new receipt on top (newest first, at most `row_limit` rows) and its outcome counted; the same
 * receipt twice changes nothing. Null when the receipt belongs to a later IST day: then the snapshot is read again.
 */
export function withReceipt(d: DashboardSnapshot, row: ReceiptRow): DashboardSnapshot | null {
  if (toMs(row.received_at) >= toMs(d.day_start) + DAY_MS) return null
  if (d.receipts.some((r) => r.receipt_id === row.receipt_id)) return d
  const receipts = [row, ...d.receipts].sort((a, b) => toMs(b.received_at) - toMs(a.received_at)).slice(0, d.row_limit)
  return { ...d, receipts, counts: { ...d.counts, [row.outcome]: d.counts[row.outcome] + 1 } }
}

/**
 * The snapshot with a decision on the accepted receipt that carries its decision id. A run's line keeps the outcome it
 * already has: the engine sends a decision again once its orders went out or were refused (brief ALG-8 B8), and the
 * first sending can arrive after it.
 */
export function withDecision(d: DashboardSnapshot, decisionId: number, decision: DecisionSummary): DashboardSnapshot {
  if (!d.receipts.some((r) => r.outcome === 'accepted' && r.decision_id === decisionId)) return d
  return {
    ...d,
    receipts: d.receipts.map((r) => (r.outcome === 'accepted' && r.decision_id === decisionId ? { ...r, decision: keepingOutcomes(r.decision, decision) } : r)),
  }
}

function keepingOutcomes(was: DecisionSummary | null, next: DecisionSummary): DecisionSummary {
  if (!was) return next
  const runs = next.runs.map((line) => {
    const known = line.outcome === null ? was.runs.find((old) => old.run_id === line.run_id && old.outcome !== null) : undefined
    return known ? { ...line, outcome: known.outcome, missing: known.missing, detail: known.detail } : line
  })
  return { ...next, runs }
}
