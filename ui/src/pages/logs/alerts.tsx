// The Alerts tab (brief ALG-8c B1, B3; approved preview docs/design/screens/logs-and-alerts): every alert as it was
// raised, newest first, grouped by IST day, 100 a page; level chips with counts; each alert with its time to the
// second, its level in an icon and a word, its title and words, and its button. A test alert from Settings is marked
// Test. The bell's list (shell/Bell.tsx) draws its alerts with the same pieces.
import { ArrowUpRightIcon, BellIcon, OctagonXIcon, TriangleAlertIcon } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { Empty, EmptyDescription, EmptyHeader, EmptyMedia, EmptyTitle } from '@/components/ui/empty'
import { FilterChip, Pager } from '@/components/app/records'
import type { AlertsPage, KeptAlert } from '@/lib/engine/types'
import { fmtTime } from '@/lib/format'
import { cn } from '@/lib/utils'
import { alertLevel, byDay } from './logWords'

export type AlertsFilter = 'all' | 'error' | 'warning'

/** An alert's level: an icon and a word in its colour, never the colour alone (standard 17.7). */
export function AlertLevel({ level, className }: { level: KeptAlert['level']; className?: string }) {
  const { word, tone } = alertLevel(level)
  const Icon = tone === 'bad' ? OctagonXIcon : TriangleAlertIcon
  return (
    <span className={cn('inline-flex items-center gap-1 font-medium whitespace-nowrap', tone === 'bad' ? 'text-destructive' : 'text-warning', className)}>
      <Icon aria-hidden="true" className="size-3.5" />
      {word}
    </span>
  )
}

/** "Test": Settings' test alert (rule F3). */
export function TestMark() {
  return <span className="ml-1.5 rounded-full border border-dashed px-1.5 text-[10px] font-medium text-muted-foreground">Test</span>
}

/** An alert's button, as it popped up with it ("Open the run"). */
export function AlertButton({ alert, onLink }: { alert: KeptAlert; onLink: (href: string) => void }) {
  if (!alert.link) return null
  const { href, label } = alert.link
  return (
    <Button size="sm" variant="outline" onClick={() => onLink(href)}>
      {label}
      <ArrowUpRightIcon data-icon="inline-end" />
    </Button>
  )
}

function AlertRow({ alert, onLink }: { alert: KeptAlert; onLink: (href: string) => void }) {
  return (
    <li className="grid grid-cols-[4rem_5.25rem_minmax(0,1fr)_auto] items-start gap-2.5 border-t px-4 py-2.5 first:border-t-0">
      <span className="font-mono">{fmtTime(alert.at)}</span>
      <AlertLevel level={alert.level} />
      <div className="min-w-0">
        <div className="font-medium">
          {alert.title}
          {alert.test && <TestMark />}
        </div>
        <div className="mt-0.5 text-muted-foreground">{alert.text}</div>
      </div>
      <div>
        <AlertButton alert={alert} onLink={onLink} />
      </div>
    </li>
  )
}

export type AlertsTabProps = {
  page?: AlertsPage
  filter: AlertsFilter
  today: string
  onFilter: (filter: AlertsFilter) => void
  onPage: (page: number) => void
  onLink: (href: string) => void
}

/** Before the first alert: what fills the list. */
function NoAlerts() {
  return (
    <Empty className="py-8">
      <EmptyHeader>
        <EmptyMedia variant="icon">
          <BellIcon />
        </EmptyMedia>
        <EmptyTitle>No alerts yet</EmptyTitle>
        <EmptyDescription>
          Alerts show here as the app raises them: a run paused or stopped, signals late, Market Data down, a login needed. They also pop up, and go to the desktop while the
          window is not in front.
        </EmptyDescription>
      </EmptyHeader>
    </Empty>
  )
}

export function AlertsTab({ page, filter, today, onFilter, onPage, onLink }: AlertsTabProps) {
  if (!page) return null
  if (page.counts.all === 0) return <NoAlerts />
  const groups = byDay(page.rows, today)
  return (
    <div className="flex flex-col">
      <div className="flex flex-wrap items-center gap-2 px-4 pb-2.5">
        <FilterChip label="All" count={page.counts.all} pressed={filter === 'all'} onClick={() => onFilter('all')} />
        <FilterChip label="Urgent" count={page.counts.urgent} pressed={filter === 'error'} onClick={() => onFilter('error')} />
        <FilterChip label="Warnings" count={page.counts.warnings} pressed={filter === 'warning'} onClick={() => onFilter('warning')} />
        <span className="ml-auto text-muted-foreground">Kept as they were raised; pop-ups and desktop notifications are unchanged</span>
      </div>
      {page.rows.length === 0 ? (
        <p className="border-t px-4 py-6 text-center text-muted-foreground">No {filter === 'error' ? 'urgent alerts' : 'warnings'} yet.</p>
      ) : (
        <div aria-label="Alerts">
          {groups.map((group) => (
            <section key={group.day} aria-label={group.label}>
              <h3 className="border-t bg-foreground/4 px-4 py-1.5 text-[11px] font-medium text-muted-foreground">{group.label}</h3>
              <ul>
                {group.rows.map((alert) => (
                  <AlertRow key={alert.notice_id} alert={alert} onLink={onLink} />
                ))}
              </ul>
            </section>
          ))}
        </div>
      )}
      <Pager page={page.page} pageRows={page.page_rows} total={page.total} onPage={onPage} />
    </div>
  )
}
