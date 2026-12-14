// A value kept outside React that any code can set and any component can read: per browser tab, never saved (what is
// saved per user lives in lib/prefs.ts). One home for the "listeners in a Set" pattern the small stores share.
import { useSyncExternalStore } from 'react'

export type Store<T> = {
  get: () => T
  /** Replace the value; readers are told only when it really changed. */
  set: (next: T) => void
  subscribe: (listener: () => void) => () => void
}

export function createStore<T>(initial: T): Store<T> {
  let value = initial
  const listeners = new Set<() => void>()
  return {
    get: () => value,
    set(next) {
      if (Object.is(next, value)) return
      value = next
      listeners.forEach((l) => l())
    },
    subscribe(listener) {
      listeners.add(listener)
      return () => {
        listeners.delete(listener)
      }
    },
  }
}

/** The store's current value, re-rendering the component when it changes. */
export function useStore<T>(store: Store<T>): T {
  return useSyncExternalStore(store.subscribe, store.get, store.get)
}
