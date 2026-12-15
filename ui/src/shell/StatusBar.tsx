// Status bar: the latest event on the left (the newest alert, Market Data event, broker session event, read at the
// broker, that is a margin read or a failed refresh, or alert address event, such as a certificate got; one that needs
// attention in its colour, such as a rejected alert or a refused certificate in red); the IST date and clock and "About
// this copy" (i) on the right. While the database is lost,
// the left side says since when (decision 0023, pick 7). Shown or hidden from the app menu.
import { useEffect, useState } from 'react'
import { CircleXIcon, InfoIcon, TriangleAlertIcon } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { Popover, PopoverContent, PopoverDescription, PopoverHeader, PopoverTitle, PopoverTrigger } from '@/components/ui/popover'
import { sessionLine } from '@/components/app/accountWords'
import { withRenewalFailing } from '@/components/app/alertWords'
import { brokerReadLine } from '@/components/app/brokerWords'
import { useAccountsLog } from '@/lib/engine/accounts'
import { useAlertAddressStatus } from '@/lib/engine/alertAddress'
import { useLatestBrokerRead } from '@/lib/engine/broker'
import { useAppState } from '@/lib/engine/app'
import { useDashboard } from '@/lib/engine/dashboard'
import { useHealth } from '@/lib/engine/health'
import { useMarketDataLog } from '@/lib/engine/marketData'
import { logLine } from '@/components/app/marketWords'
import { decisionRef, eventLine } from '@/lib/engine/words'
import { fmtClock, fmtDay, toMs } from '@/lib/format'
import { shell, useShell } from '@/lib/shellState'
import { cn } from '@/lib/utils'
import { ABOUT_NOTE, AboutDetails } from './About'

function useNow(everyMs: number) {
  const [now, setNow] = useState(() => Date.now())
  useEffect(() => {
    const id = setInterval(() => setNow(Date.now()), everyMs)
    return () => clearInterval(id)
  }, [everyMs])
  return now
}

/** The newest of the latest alert, Market Data event, broker session event, read at the broker and alert address event. */
type Latest = { at: string; text: string; tone?: 'warn' | 'bad'; ref?: string }

function LatestEvent() {
  const app = useAppState()
  const health = useHealth()
  const receipt = useDashboard((d) => d.receipts[0] ?? null).data
  const marketLog = useMarketDataLog().data?.[0] ?? null
  const brokerLog = useAccountsLog().data?.[0] ?? null
  const brokerRead = useLatestBrokerRead()
  const address = useAlertAddressStatus().data ?? null
  const addressEvent = address?.latest ?? null
  if (health?.database.state === 'down')
    return (
      <span role="status" className="flex items-center gap-1.5 text-destructive">
        <CircleXIcon className="size-3.5" aria-hidden="true" />
        Database not reachable since {fmtClock(health.database.since)}
      </span>
    )
  if (app?.state !== 'running') return <span className="text-muted-foreground">Starting</span>
  // the newest of the five sources (approved previews of ALG-5, ALG-6 and ALG-7)
  const candidates: Latest[] = []
  if (receipt)
    candidates.push({
      at: receipt.received_at,
      text: eventLine(receipt),
      tone: receipt.outcome === 'rejected' ? 'bad' : undefined,
      ref: receipt.outcome === 'accepted' && receipt.decision_id !== null ? decisionRef(receipt.decision_id) : undefined,
    })
  if (marketLog) candidates.push({ at: marketLog.at, text: logLine(marketLog) })
  if (brokerLog) candidates.push({ at: brokerLog.at, ...sessionLine(brokerLog) })
  if (brokerRead) candidates.push({ at: brokerRead.at, ...brokerReadLine(brokerRead) })
  const addressLine: Latest | null = addressEvent
    ? { at: addressEvent.at, text: addressEvent.text, tone: addressEvent.level === 'error' ? 'bad' : addressEvent.level === 'warning' ? 'warn' : undefined }
    : null
  if (addressLine) candidates.push(addressLine)
  const newest = candidates.reduce<Latest | null>((found, c) => (!found || toMs(c.at) > toMs(found.at) ? c : found), null)
  if (!newest) return <span className="text-muted-foreground">No events yet</span>
  // a failing renewal stays in view after newer events (the address's own event already says it)
  const latest = newest === addressLine ? newest : withRenewalFailing(newest, address)
  if (latest.tone)
    return (
      <span role="status" className={cn('flex min-w-0 items-center gap-1.5', latest.tone === 'bad' ? 'text-destructive' : 'text-warning')}>
        {latest.tone === 'bad' ? <CircleXIcon className="size-3.5 shrink-0" aria-hidden="true" /> : <TriangleAlertIcon className="size-3.5 shrink-0" aria-hidden="true" />}
        <span className="truncate">
          {fmtClock(latest.at)} · {latest.text}
        </span>
      </span>
    )
  return (
    <span className="flex min-w-0 items-center gap-2">
      <span className="text-muted-foreground">Latest</span>
      <span className="truncate">
        {fmtClock(latest.at)} · {latest.text}
        {latest.ref && (
          <>
            {' · '}
            <span className="font-mono">{latest.ref}</span>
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
