// The desktop shell's state: starting, running (About and health) or failed (the start-up check report). The window
// listens for changes before it asks for the current state, so no change is missed; `revision` keeps a late answer
// from replacing a newer one.
import { listen } from '@tauri-apps/api/event'
import { createStore, useStore } from '../store'
import { engine } from './api'
import { health } from './health'
import type { AppState } from './types'

const store = createStore<AppState | null>(null)

function accept(next: AppState) {
  const now = store.get()
  if (now && next.revision < now.revision) return
  store.set(next)
  if (next.state === 'running') health.set(next.health)
}

export const app = {
  get: store.get,
  /** Call once before the first render. Rejects when the page is not inside the desktop shell. */
  async init() {
    await listen<AppState>('app-state', (e) => accept(e.payload))
    accept(await engine.appState())
  },
  /** Start-up again after a failed check (the Retry button). */
  async retry() {
    accept(await engine.retryStartup())
  },
}

/** The shell's state; null only before `app.init` has answered. */
export function useAppState(): AppState | null {
  return useStore(store)
}
