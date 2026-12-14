// The latest value of something, for callbacks that must stay stable (a window listener, a memoised toolbar's
// commands) yet act on the current props. Written after each commit, never during render (React's rules for refs).
import { useLayoutEffect, useRef } from 'react'

export function useLatest<T>(value: T) {
  const ref = useRef(value)
  useLayoutEffect(() => {
    ref.current = value
  })
  return ref
}
