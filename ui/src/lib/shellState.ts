// Shell state for this window that is not saved: which overlay is open. Saved preferences live in lib/prefs.ts.
import { createStore, useStore } from './store'

type Overlay = 'palette' | 'shortcuts' | 'appearance' | 'about' | null

type State = { overlay: Overlay }

const store = createStore<State>({ overlay: null })

export const shell = {
  get: store.get,
  subscribe: store.subscribe,
  open: (overlay: Overlay) => store.set({ overlay }),
  close: () => store.set({ overlay: null }),
}

export function useShell(): State {
  return useStore(store)
}

/** Row size, one global choice: S / M / L (their keys). Stored as the density pref. */
export const DENSITY_OF = { S: 'compact', M: 'normal', L: 'relaxed' } as const
