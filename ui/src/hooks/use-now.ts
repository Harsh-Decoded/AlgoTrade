// The time now, kept current: read again every `everyMs`, for clocks and countdowns (the status bar's clock, a run's
// late light and its 10-second wait for fresh prices).
import { useEffect, useState } from 'react'

/** Milliseconds since the epoch, read again every `everyMs`. */
export function useNow(everyMs: number): number {
  const [now, setNow] = useState(() => Date.now())
  useEffect(() => {
    const id = setInterval(() => setNow(Date.now()), everyMs)
    return () => clearInterval(id)
  }, [everyMs])
  return now
}
