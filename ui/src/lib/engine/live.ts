// Engine events into the window: receipts and decisions update the Dashboard snapshot in place (and a receipt has the
// Strategies view and the Received tab read again, a decision the Received tab), health goes to the health store, a refused alert and the in-app
// alerts raise a toast (with the alert's button, such as "Add alert"), Market Data's, the client accounts' and the alert
// address's status and log lines update their queries, a read at the broker that ended asks for its account's view
// again, a changed strategy has the Strategies view read again, the runs' cards arrive whole (lib/engine/runs.ts), and a
// written paper order, fill, cancel, intent or trade mark has the records screens read again (lib/engine/records.ts).
// When the engine says events were dropped (a slow window), or the database is back, everything is read again. The
// tray's Stop new orders and Quit open their dialogs.
import type { QueryClient } from '@tanstack/react-query'
import { listen } from '@tauri-apps/api/event'
import { runsDialog } from '../runsDialog'
import { toast } from '../toast'
import { DASHBOARD_KEY, markArrived, withDecision, withReceipt } from './dashboard'
import { health } from './health'
import { acceptAccounts, acceptAccountsLogRow, reloadAccounts } from './accounts'
import { acceptAccountLogRow, acceptBrokerRead, reloadBroker } from './broker'
import { acceptAlertAddress, reloadAlertAddress } from './alertAddress'
import { acceptLogRow, acceptStatus, INSTRUMENTS_KEY, reloadMarketData } from './marketData'
import { receivedAfterMessage, reloadReceived } from './received'
import { recordsWritten, reloadRecords } from './records'
import { acceptRuns, reloadRuns } from './runs'
import { reloadStrategies, strategiesAfterMessage } from './strategies'
import type { DashboardSnapshot, EngineEvent } from './types'

/** Starts listening; resolves to the function that stops. */
export async function startLive(qc: QueryClient): Promise<() => void> {
  const reload = () => void qc.invalidateQueries({ queryKey: DASHBOARD_KEY })
  const stopEvents = await listen<EngineEvent>('engine-event', ({ payload: e }) => {
    switch (e.kind) {
      case 'receipt': {
        markArrived(e.row.receipt_id)
        strategiesAfterMessage(qc)
        receivedAfterMessage(qc)
        const d = qc.getQueryData<DashboardSnapshot>(DASHBOARD_KEY)
        if (!d) return
        const next = withReceipt(d, e.row)
        if (next) qc.setQueryData(DASHBOARD_KEY, next)
        else reload()
        return
      }
      case 'decision': {
        // a decision, or the same one again once its runs' orders went out or were refused (brief ALG-8 B8)
        receivedAfterMessage(qc)
        const d = qc.getQueryData<DashboardSnapshot>(DASHBOARD_KEY)
        if (d) qc.setQueryData(DASHBOARD_KEY, withDecision(d, e.decision_id, e.decision))
        return
      }
      case 'health': {
        const wasDown = health.get()?.database.state === 'down'
        health.set(e.health)
        if (wasDown && e.health.database.state === 'up') {
          reload()
          reloadStrategies(qc)
          reloadReceived(qc)
          reloadAlertAddress(qc)
          reloadRuns(qc)
        }
        return
      }
      case 'alert_refused':
        toast.push({
          tone: 'bad',
          title: 'Alert refused',
          body: `The database is not reachable, so TradingView got an error (503) and nothing was traded. The alert is in the app log (trace id ${e.trace_id}).`,
        })
        return
      case 'market_data':
        acceptStatus(qc, e.status)
        return
      case 'market_data_log':
        acceptLogRow(qc, e.row)
        return
      case 'instruments':
        void qc.invalidateQueries({ queryKey: INSTRUMENTS_KEY })
        return
      case 'accounts':
        acceptAccounts(qc, e.status)
        return
      case 'accounts_log':
        acceptAccountsLogRow(qc, e.row)
        acceptAccountLogRow(qc, e.row)
        return
      case 'broker_read':
        acceptBrokerRead(qc, e)
        return
      case 'notice':
        toast.push(
          { tone: e.level === 'error' ? 'bad' : 'warn', title: e.title, body: e.text, href: e.link?.href, actionLabel: e.link?.label },
          e.level === 'error' ? 20_000 : 12_000,
        )
        return
      case 'strategies':
        reloadStrategies(qc)
        return
      case 'alert_address':
        acceptAlertAddress(qc, e.status)
        return
      case 'runs':
        acceptRuns(qc, e.runs)
        return
      case 'records':
        recordsWritten(qc)
    }
  })
  const stopLagged = await listen('engine-lagged', () => {
    reload()
    reloadMarketData(qc)
    reloadAccounts(qc)
    reloadBroker(qc)
    reloadStrategies(qc)
    reloadReceived(qc)
    reloadAlertAddress(qc)
    reloadRuns(qc)
    reloadRecords(qc)
  })
  // the tray's menu, and a window closed where the desktop shows no tray, open their dialog (brief ALG-8 K1, K2)
  const stopTray = await listen<string>('tray-action', ({ payload }) => {
    if (payload === 'stop_new_orders') runsDialog.stopNewOrders()
    else if (payload === 'quit') runsDialog.quit()
    else if (payload === 'quit_without_tray') runsDialog.quit(true)
  })
  return () => {
    stopEvents()
    stopLagged()
    stopTray()
  }
}
