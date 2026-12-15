// The alert address (brief ALG-7 part 7b): its status in short, for the TradingView light, the Dashboard signal, the
// status bar and the top of the TradingView alerts screen; and the Setup tab's view. The status is read once the engine
// runs, then arrives whole with every change (the engine's "alert_address" event, lib/engine/live.ts), which also has
// the Setup tab read again. The Setup tab is read every 15 s while it shows too, for what moves with the clock (the
// listening line, the days left, the checks Let's Encrypt allows again).
import { useQuery, type QueryClient } from '@tanstack/react-query'
import { engine } from './api'
import { useAppState } from './app'
import type { AlertAddressStatus } from './types'

export const ALERT_ADDRESS_STATUS_KEY = ['engine', 'alert-address-status'] as const
export const ALERT_ADDRESS_KEY = ['engine', 'alert-address'] as const

/** While the Setup tab shows. */
const VIEW_REFRESH_MS = 15_000

const useRunning = () => useAppState()?.state === 'running'

/** The alert address status (or a part of it); undefined until it has loaded. */
export function useAlertAddressStatus<T = AlertAddressStatus>(select?: (s: AlertAddressStatus) => T) {
  return useQuery({
    queryKey: ALERT_ADDRESS_STATUS_KEY,
    queryFn: () => engine.alertAddressStatus(),
    enabled: useRunning(),
    staleTime: Infinity,
    retry: false,
    select,
  })
}

/** The Setup tab. */
export function useAlertAddressView() {
  return useQuery({
    queryKey: ALERT_ADDRESS_KEY,
    queryFn: () => engine.alertAddress(),
    enabled: useRunning(),
    staleTime: 0,
    refetchInterval: VIEW_REFRESH_MS,
    retry: false,
  })
}

/**
 * The engine's newest status: it replaces the one shown (a read still under way is dropped first, so an older answer
 * cannot overwrite it), and the Setup tab is read again.
 */
export function acceptAlertAddress(qc: QueryClient, status: AlertAddressStatus) {
  void qc.cancelQueries({ queryKey: ALERT_ADDRESS_STATUS_KEY }).finally(() => qc.setQueryData(ALERT_ADDRESS_STATUS_KEY, status))
  void qc.invalidateQueries({ queryKey: ALERT_ADDRESS_KEY })
}

/** After a missed event, or the database back: read both again. */
export function reloadAlertAddress(qc: QueryClient) {
  void qc.invalidateQueries({ queryKey: ALERT_ADDRESS_STATUS_KEY })
  void qc.invalidateQueries({ queryKey: ALERT_ADDRESS_KEY })
}
