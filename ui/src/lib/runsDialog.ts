// Which app-wide strategy runs dialog is open (brief ALG-8 F5, F6, E9, K1; brief ALG-9 A1 to A3): Stop new orders, Allow
// new orders, Square off everything, Quit, Set paper money, Start a new paper period and turning live trading on or off. The dialogs sit in the shell, so the header, the
// tray, the Dashboard, Running strategies, New strategy run and Paper trading open the same ones.
import { createStore, useStore } from '@/lib/store'

export type RunsDialogState =
  | { kind: 'closed' }
  /** Stop new orders on every run; `change` is "Change what still runs…" while they are already stopped. */
  | { kind: 'stop_new_orders'; change: boolean }
  | { kind: 'allow_new_orders' }
  | { kind: 'square_off_everything' }
  /** Quit asks first while a run is not stopped; `noTray`: the window was closed on a desktop without a tray (K2). */
  | { kind: 'quit'; noTray: boolean }
  | { kind: 'paper_money'; accountId: string }
  | { kind: 'new_period'; accountId: string }
  /** the header's Live switch: turn live trading on (checks, LIVE typed) or off */
  | { kind: 'live_on' }
  | { kind: 'live_off' }

const store = createStore<RunsDialogState>({ kind: 'closed' })

export const runsDialog = {
  get: store.get,
  subscribe: store.subscribe,
  stopNewOrders: (change = false) => store.set({ kind: 'stop_new_orders', change }),
  allowNewOrders: () => store.set({ kind: 'allow_new_orders' }),
  squareOffEverything: () => store.set({ kind: 'square_off_everything' }),
  quit: (noTray = false) => store.set({ kind: 'quit', noTray }),
  paperMoney: (accountId: string) => store.set({ kind: 'paper_money', accountId }),
  newPeriod: (accountId: string) => store.set({ kind: 'new_period', accountId }),
  liveOn: () => store.set({ kind: 'live_on' }),
  liveOff: () => store.set({ kind: 'live_off' }),
  close: () => store.set({ kind: 'closed' }),
}

export function useRunsDialog(): RunsDialogState {
  return useStore(store)
}
