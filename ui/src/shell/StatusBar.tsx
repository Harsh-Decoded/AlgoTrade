// Status bar: the latest event on the left; the IST date and clock and "About this copy" (i) on the right. While the
// database is lost, the left side says since when (decision 0023, pick 7). Shown or hidden from the app menu.
import { useEffect, useState } from 'react'
import { CircleXIcon, InfoIcon } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { Popover, PopoverContent, PopoverDescription, PopoverHeader, PopoverTitle, PopoverTrigger } from '@/components/ui/popover'
import { useAppState } from '@/lib/engine/app'
import { useDashboard } from '@/lib/engine/dashboard'
import { useHealth } from '@/lib/engine/health'
import { useMarketDataLog } from '@/lib/engine/marketData'
import { logLine } from '@/components/app/marketWords'
import { decisionRef, eventLine } from '@/lib/engine/words'
import { fmtClock, fmtDay, toMs } from '@/lib/format'
import { shell, useShell } from '@/lib/shellState'
import { ABOUT_NOTE, AboutDetails } from './About'

function useNow(everyMs: number) {
  const [now, setNow] = useState(() => Date.now())
  useEffect(() => {
    const id = setInterval(() => setNow(Date.now()), everyMs)
    return () => clearInterval(id)
  }, [everyMs])
  return now
}

function LatestEvent() {
  const app = useAppState()
  const health = useHealth()
  const latest = useDashboard((d) => d.receipts[0] ?? null).data
  const latestLog = useMarketDataLog().data?.[0] ?? null
  if (health?.database.state === 'down')
    return (
      <span role="status" className="flex items-center gap-1.5 text-destructive">
        <CircleXIcon className="size-3.5" aria-hidden="true" />
        Database not reachable since {fmtClock(health.database.since)}
      </span>
    )
  if (app?.state !== 'running') return <span className="text-muted-foreground">Starting</span>
  // the newer of the latest alert and the latest Market Data event (approved previews of ALG-5)
  if (latestLog && (!latest || toMs(latestLog.at) > toMs(latest.received_at)))
    return (
      <span className="flex min-w-0 items-center gap-2">
        <span className="text-muted-foreground">Latest</span>
        <span className="truncate">
          {fmtClock(latestLog.at)} · {logLine(latestLog)}
        </span>
      </span>
    )
  if (!latest) return <span className="text-muted-foreground">No events yet</span>
  return (
    <span className="flex min-w-0 items-center gap-2">
      <span className="text-muted-foreground">Latest</span>
      <span className="truncate">
        {fmtClock(latest.received_at)} · {eventLine(latest)}
        {latest.outcome === 'accepted' && latest.decision_id !== null && (
          <>
            {' · '}
            <span className="font-mono">{decisionRef(latest.decision_id)}</span>
          </>
        )}
      </span>
    </span>
  )
}

export function StatusBar() {
  const now = useNow(1000)
  const { overlay } = useShell()
  return (
    <footer
      data-region="status"
      aria-label="Status bar"
      className="flex h-(--status-height) shrink-0 items-center gap-2 overflow-hidden bg-sidebar px-2 text-xs whitespace-nowrap text-sidebar-foreground"
    >
      <LatestEvent />
      <div className="ml-auto flex items-center gap-2">
        <span>{fmtDay(now)}</span>
        <span className="font-mono">{fmtClock(now)}</span>
        <Popover open={overlay === 'about'} onOpenChange={(o) => (o ? shell.open('about') : shell.close())}>
          <PopoverTrigger render={<Button variant="ghost" size="icon-xs" aria-label="About this copy" />}>
            <InfoIcon />
          </PopoverTrigger>
          <PopoverContent side="top" align="end" className="w-[min(30rem,calc(100vw-2rem))]">
            <PopoverHeader>
              <PopoverTitle>About this copy</PopoverTitle>
              <PopoverDescription>{ABOUT_NOTE}</PopoverDescription>
            </PopoverHeader>
            <AboutDetails />
          </PopoverContent>
        </Popover>
      </div>
    </footer>
  )
}
