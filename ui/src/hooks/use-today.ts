// The IST calendar day, kept current: read once, then checked every minute, so a page left open past midnight moves
// to the new day.
import { useEffect, useState } from 'react'
import { istDay } from '@/lib/format'

const CHECK_MS = 60_000

/** The IST day, "2026-12-15". */
export function useToday(): string {
  const [today, setToday] = useState(() => istDay(Date.now()) ?? '')
  useEffect(() => {
    const id = setInterval(() => setToday(istDay(Date.now()) ?? ''), CHECK_MS)
    return () => clearInterval(id)
  }, [])
  return today
}
