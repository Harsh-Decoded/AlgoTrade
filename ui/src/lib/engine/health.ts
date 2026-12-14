// Connection health (decision 0023, pick 7): the header lights, the Dashboard signal row, the status bar and the
// banner all read this one value. Set from the start-up answer, every Health event and every Dashboard snapshot; a
// value older than the one held (by the database state's `since`) is dropped.
import { createStore, useStore } from '../store'
import { toMs } from '../format'
import type { Health } from './types'

const store = createStore<Health | null>(null)

export const health = {
  get: store.get,
  set(next: Health) {
    const now = store.get()
    if (now && toMs(next.database.since) < toMs(now.database.since)) return
    store.set(next)
  },
}

/** The current health; null while the engine is starting. */
export function useHealth(): Health | null {
  return useStore(store)
}
