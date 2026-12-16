// Status bar: the Live log button (brief ALG-8c D2) and the latest event on the left (the newest alert, Market Data
// event, broker session event, read at the broker, that is a margin read or a failed refresh, or alert address event,
// such as a certificate got; one that needs attention in its colour, such as a rejected alert or a refused certificate
// in red; an accepted alert's decision number opens its chain, ALG-8c C4); the IST date and clock and "About this copy"
// (i) on the right, after the strategy runs' next timed action (brief ALG-8). While the database is lost, the left side
// says since when (decision 0023, pick 7). Shown or hidden from the app menu.
import { useState } from 'react'
import { CircleXIcon, InfoIcon, TriangleAlertIcon } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { Popover, PopoverContent, PopoverDescription, PopoverHeader, PopoverTitle, PopoverTrigger } from '@/components/ui/popover'
import { ABOUT_NOTE, AboutDetails } from '@/components/app/about'
import { sessionLine } from '@/components/app/accountWords'
import { ChainLink, chainHref } from '@/components/app/chainLink'
import { withRenewalFailing } from '@/components/app/alertWords'
import { brokerReadLine } from '@/components/app/brokerWords'
import { nextActionWords } from '@/components/app/runWords'
import { useNow } from '@/hooks/use-now'
import { useAccountsLog } from '@/lib/engine/accounts'
import { useAlertAddressStatus } from '@/lib/engine/alertAddress'
import { useLatestBrokerRead } from '@/lib/engine/broker'
import { useAppState } from '@/lib/engine/app'
import { useDashboard } from '@/lib/engine/dashboard'
import { useHealth } from '@/lib/engine/health'
import { useMarketDataLog } from '@/lib/engine/marketData'
import { useRuns } from '@/lib/engine/runs'
import { logLine } from '@/components/app/marketWords'
import { eventLine } from '@/lib/engine/words'
import { fmtClock, fmtDay, istDay, toMs } from '@/lib/format'
import { shell, useShell } from '@/lib/shellState'
import { cn } from '@/lib/utils'
import { workspace } from '@/workspace/controller'
import { LiveLog, LiveLogButton } from './LiveLog'

/** The newest of the latest alert, Market Data event, broker session event, read at the broker and alert address event. */
type Latest = { at: string; text: string; tone?: 'warn' | 'bad'; decisionId?: number }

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
      decisionId: receipt.outcome === 'accepted' && receipt.decision_id !== null ? receipt.decision_id : undefined,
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
        {latest.decisionId !== undefined && (
          <>
            {' · '}
            <ChainLink id={latest.decisionId} onOpen={(id) => workspace.openLink(chainHref(id))} />
          </>
        )}
      </span>
    </span>
  )
}

/** The soonest timed action of any run (brief ALG-8 screens: "Next 13:30 roll NIFTY ADC TF #1"). */
function NextAction({ today }: { today: string }) {
  const next = useRuns((p) => p.schedule[0] ?? null).data ?? null
  if (!next) return null
  return (
    <>
      <span className="text-muted-foreground">Next</span>
      <span className={cn(next.waits && 'text-warning')}>{nextActionWords(next, today)}</span>
      <span className="mx-1 h-4 w-px bg-sidebar-border" aria-hidden="true" />
    </>
  )
}

export function StatusBar() {
  const now = useNow(1000)
  const { overlay } = useShell()
  const [live, setLive] = useState(false)
  return (
    <>
      {live && <LiveLog onClose={() => setLive(false)} />}
      <footer
        data-region="status"
        aria-label="Status bar"
        className="flex h-(--status-height) shrink-0 items-center gap-2 overflow-hidden bg-sidebar px-2 text-xs whitespace-nowrap text-sidebar-foreground"
      >
        <LiveLogButton open={live} onToggle={() => setLive(!live)} />
        <span className="h-4 w-px bg-sidebar-border" aria-hidden="true" />
        <LatestEvent />
        <div className="ml-auto flex items-center gap-2">
          <NextAction today={istDay(now) ?? ''} />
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
    </>
  )
}
