// Engine events into the window: receipts and decisions update the Dashboard snapshot in place, health goes to the
// health store, a refused alert raises a toast. When the engine says events were dropped (a slow window), or the
// database is back, the snapshot is read again.
import type { QueryClient } from '@tanstack/react-query'
import { listen } from '@tauri-apps/api/event'
import { toast } from '../toast'
import { DASHBOARD_KEY, markArrived, withDecision, withReceipt } from './dashboard'
import { health } from './health'
import type { DashboardSnapshot, EngineEvent } from './types'

/** Starts listening; resolves to the function that stops. */
export async function startLive(qc: QueryClient): Promise<() => void> {
  const reload = () => void qc.invalidateQueries({ queryKey: DASHBOARD_KEY })
  const stopEvents = await listen<EngineEvent>('engine-event', ({ payload: e }) => {
    switch (e.kind) {
      case 'receipt': {
        markArrived(e.row.receipt_id)
        const d = qc.getQueryData<DashboardSnapshot>(DASHBOARD_KEY)
        if (!d) return
        const next = withReceipt(d, e.row)
        if (next) qc.setQueryData(DASHBOARD_KEY, next)
        else reload()
        return
      }
      case 'decision': {
        const d = qc.getQueryData<DashboardSnapshot>(DASHBOARD_KEY)
        if (d) qc.setQueryData(DASHBOARD_KEY, withDecision(d, e.decision_id, e.decision))
        return
      }
      case 'health': {
        const wasDown = health.get()?.database.state === 'down'
        health.set(e.health)
        if (wasDown && e.health.database.state === 'up') reload()
        return
      }
      case 'alert_refused':
        toast.push({
          tone: 'bad',
          title: 'Alert refused',
          body: `The database is not reachable, so TradingView got an error (503) and nothing was traded. The alert is in the app log (trace id ${e.trace_id}).`,
        })
    }
  })
  const stopLagged = await listen('engine-lagged', reload)
  return () => {
    stopEvents()
    stopLagged()
  }
}
