// The bell (brief ALG-8c B2, PICK 62; approved preview docs/design/screens/logs-and-alerts, "The bell opened"): in the
// header between PAPER and the app menu (the Live switch comes left of it with live trading). It counts the alerts this
// PC has not shown yet: red when one of them is urgent, amber when all are warnings, nothing when all are seen. Its list
// shows the newest 20 with their buttons, the unseen ones marked; "All alerts" opens the Alerts tab. Opening it marks
// them seen, remembered on this PC (lib/engine/logs.ts).
import { useState } from 'react'
import { BellIcon, OctagonXIcon, ScrollTextIcon, TriangleAlertIcon, XIcon } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { Popover, PopoverContent, PopoverTitle, PopoverTrigger } from '@/components/ui/popover'
import { CountBadge } from '@/components/app/badges'
import { useToday } from '@/hooks/use-today'
import { useBell, useSeenThrough } from '@/lib/engine/logs'
import type { BellSummary, KeptAlert } from '@/lib/engine/types'
import { cn } from '@/lib/utils'
import { workspace } from '@/workspace/controller'
import { AlertButton, TestMark } from '@/pages/logs/alerts'
import { alertLevel, bellNote, bellTime } from '@/pages/logs/logWords'

/** The bell's name for screen readers: what its count says. */
export function bellLabel(summary: BellSummary | undefined): string {
  if (!summary || summary.unseen === 0) return 'Alerts'
  return `Alerts: ${summary.unseen} not seen${summary.urgent ? ', one of them urgent' : ''}`
}

function BellItem({ alert, unseen, today, onLink }: { alert: KeptAlert; unseen: boolean; today: string; onLink: (href: string) => void }) {
  const { word, tone } = alertLevel(alert.level)
  const Icon = tone === 'bad' ? OctagonXIcon : TriangleAlertIcon
  return (
    <li className="grid grid-cols-[0.5rem_1rem_minmax(0,1fr)] gap-2 border-b py-2.5 pr-3.5 pl-2.5">
      <span className={cn('mt-[5px] size-[7px] rounded-full', unseen && 'bg-primary')} aria-hidden="true" />
      <Icon className={cn('mt-0.5 size-3.5', tone === 'bad' ? 'text-destructive' : 'text-warning')} aria-hidden="true" />
      <div className="min-w-0">
        <div className="leading-tight font-medium">
          <span className="sr-only">
            {word}
            {unseen ? ', not seen' : ''}:{' '}
          </span>
          {alert.title}
          {alert.test && <TestMark />}
        </div>
        <div className="mt-0.5 line-clamp-2 text-[11.5px] text-muted-foreground">{alert.text}</div>
        <div className="mt-1.5 flex items-center gap-2 text-[11px] text-muted-foreground">
          <span className="font-mono">{bellTime(alert.at, today)}</span>
          <AlertButton alert={alert} onLink={onLink} />
        </div>
      </div>
    </li>
  )
}

export type BellListProps = {
  summary: BellSummary | undefined
  /** the newest alert seen before the list was opened (its unseen ones keep their mark while it is open) */
  seenBefore: number | null
  /** how many were not seen when it was opened */
  unseenBefore: number
  today: string
  onClose: () => void
  onLink: (href: string) => void
  onAll: () => void
}

/** The bell's list as drawn, from plain values (tests): the head, the newest alerts and "All alerts". */
export function BellList({ summary, seenBefore, unseenBefore, today, onClose, onLink, onAll }: BellListProps) {
  const newest = summary?.newest ?? []
  return (
    <>
      <div className="flex items-center gap-2 border-b px-3.5 pt-1 pb-2">
        <PopoverTitle className="font-semibold">Alerts</PopoverTitle>
        {newest.length > 0 && <span className="text-muted-foreground">{bellNote(unseenBefore, newest.length)}</span>}
        <Button variant="ghost" size="icon-xs" aria-label="Close" className="ml-auto" onClick={onClose}>
          <XIcon />
        </Button>
      </div>
      {newest.length === 0 ? (
        <p className="border-b px-3.5 py-5 text-center text-muted-foreground">No alerts yet. They show here as the app raises them.</p>
      ) : (
        <ul aria-label="The newest alerts" className="max-h-[min(32rem,70vh)] overflow-y-auto">
          {newest.map((alert) => (
            <BellItem key={alert.notice_id} alert={alert} unseen={seenBefore === null || alert.notice_id > seenBefore} today={today} onLink={onLink} />
          ))}
        </ul>
      )}
      <div className="flex items-center justify-between gap-2 px-3.5 pt-2 pb-1">
        <span className="text-muted-foreground">Opening this list marks them seen.</span>
        <Button size="sm" variant="outline" onClick={onAll}>
          <ScrollTextIcon data-icon="inline-start" />
          All alerts
        </Button>
      </div>
    </>
  )
}

/** The bell's button with its count (rule B2), from plain values (tests). */
export function BellButton({ summary, open, ...props }: { summary: BellSummary | undefined; open: boolean } & React.ComponentProps<typeof Button>) {
  const unseen = summary?.unseen ?? 0
  return (
    <Button variant="ghost" size="icon-lg" aria-label={bellLabel(summary)} className={cn('relative', open && 'bg-muted')} {...props}>
      <BellIcon />
      {unseen > 0 && <CountBadge count={unseen} tone={summary?.urgent ? 'destructive' : 'warning'} />}
    </Button>
  )
}

export function Bell() {
  const today = useToday()
  const [seen, markSeen] = useSeenThrough()
  const bell = useBell(seen)
  const [open, setOpen] = useState(false)
  const [before, setBefore] = useState<{ seen: number | null; unseen: number }>({ seen: null, unseen: 0 })
  const newest = bell.data?.newest ?? []
  const openChange = (next: boolean) => {
    // What the list shows was seen: on opening, and again on closing for alerts that came while it was open.
    if (next) setBefore({ seen, unseen: bell.data?.unseen ?? 0 })
    markSeen(newest)
    setOpen(next)
  }
  const go = (href: string) => {
    openChange(false)
    workspace.openLink(href)
  }
  return (
    <Popover open={open} onOpenChange={openChange}>
      <PopoverTrigger render={<BellButton summary={bell.data} open={open} />} />
      <PopoverContent align="end" className="w-[min(27.5rem,calc(100vw-2rem))] gap-0 p-0 py-1.5">
        <BellList
          summary={bell.data}
          seenBefore={before.seen}
          unseenBefore={before.unseen}
          today={today}
          onClose={() => openChange(false)}
          onLink={go}
          onAll={() => go('/logs?tab=alerts')}
        />
      </PopoverContent>
    </Popover>
  )
}
