// The Audit log tab (brief ALG-8c E1; approved preview docs/design/screens/logs-and-alerts, Audit log): every audit
// entry, newest first, as it was written, 100 a page. One IST day or all days; who wrote it (You, the app, TradingView),
// each with its count; and its kind (messages and decisions, runs and paper, strategies, client accounts and broker,
// Market Data and instruments, the alert address, the app). Read-only: entries are never changed or deleted.
import { BotIcon, CalendarIcon, ListFilterIcon, RadioIcon, ScrollTextIcon, UserIcon } from 'lucide-react'
import { Empty, EmptyDescription, EmptyHeader, EmptyMedia, EmptyTitle } from '@/components/ui/empty'
import { NativeSelect, NativeSelectOption } from '@/components/ui/native-select'
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from '@/components/ui/table'
import { ChainLink } from '@/components/app/chainLink'
import { FilterChip, Pager, STICKY_HEAD, TableScroll, dayWords } from '@/components/app/records'
import { ErrorState } from '@/components/app/states'
import { Skeleton } from '@/components/ui/skeleton'
import type { AuditActor, AuditKind, AuditPage, AuditRow } from '@/lib/engine/types'
import { cn } from '@/lib/utils'
import { AUDIT_KINDS, auditDetails, auditTime, whoWord } from './logWords'

const ALL_DAYS = 'all'

/** Who wrote an entry, as a small pill with its icon (never the colour alone). */
function Who({ actor }: { actor: AuditActor }) {
  const Icon = actor === 'operator' ? UserIcon : actor === 'system' ? BotIcon : RadioIcon
  return (
    <span
      className={cn(
        'inline-flex h-5 items-center gap-1 rounded-full px-2 text-[11px] font-medium whitespace-nowrap',
        actor === 'operator' ? 'bg-primary/14 text-primary' : 'bg-muted text-foreground',
      )}
    >
      <Icon aria-hidden="true" className="size-3" />
      {whoWord(actor)}
    </span>
  )
}

/** An entry's details as written: "name: value · name: before → after", two lines at most (the row's title has them all). */
function Details({ details }: { details: AuditRow['details'] }) {
  const pairs = auditDetails(details)
  if (pairs.length === 0) return <span className="text-muted-foreground">none</span>
  return (
    <div className="line-clamp-2 text-[11px] whitespace-normal text-muted-foreground" title={pairs.map((p) => `${p.name}: ${p.value}`).join('\n')}>
      {pairs.map((p, i) => (
        <span key={p.name}>
          {i > 0 && ' · '}
          {p.name}: <span className="font-mono">{p.value}</span>
        </span>
      ))}
    </div>
  )
}

function AuditLine({ row, allDays, onChain }: { row: AuditRow; allDays: boolean; onChain: (decisionId: number) => void }) {
  return (
    <TableRow className="[&>td]:py-1.5 [&>td]:align-top">
      <TableCell className="pl-4 font-mono whitespace-nowrap">{auditTime(row.at, allDays)}</TableCell>
      <TableCell>
        <Who actor={row.actor} />
      </TableCell>
      <TableCell className="min-w-48 whitespace-normal">
        <div>{row.words}</div>
        <div className="font-mono text-[10.5px] text-muted-foreground">{row.event}</div>
      </TableCell>
      <TableCell>
        <span className="rounded-[5px] border border-dashed px-1.5 py-px text-[10px] font-semibold tracking-[0.04em] text-muted-foreground">{row.mode.toUpperCase()}</span>
      </TableCell>
      <TableCell className="font-mono">{row.decision_id !== null ? <ChainLink id={row.decision_id} onOpen={onChain} /> : <span className="text-muted-foreground">none</span>}</TableCell>
      <TableCell className="pr-4">
        <Details details={row.details} />
      </TableCell>
    </TableRow>
  )
}

export type AuditTabProps = {
  page: AuditPage | undefined
  error: unknown
  /** the day shown; null for all days */
  day: string | null
  days: string[]
  today: string
  who: AuditActor | null
  kind: AuditKind | null
  onDay: (day: string | null) => void
  onWho: (who: AuditActor | null) => void
  onKind: (kind: AuditKind | null) => void
  onPage: (page: number) => void
  onChain: (decisionId: number) => void
  onRetry: () => void
}

export function AuditTab(props: AuditTabProps) {
  const { page, error, day, days, today, who, kind } = props
  const counts = page?.counts
  const allDays = day === null
  return (
    <div className="flex flex-col">
      <div className="flex flex-wrap items-center gap-2 px-4 pb-2.5">
        <span className="inline-flex items-center gap-1.5">
          <CalendarIcon aria-hidden="true" className="size-3.5 text-muted-foreground" />
          <NativeSelect aria-label="Day" value={day ?? ALL_DAYS} onChange={(e) => props.onDay(e.target.value === ALL_DAYS ? null : e.target.value)}>
            {days.map((d) => (
              <NativeSelectOption key={d} value={d}>
                {dayWords(d, today)}
              </NativeSelectOption>
            ))}
            <NativeSelectOption value={ALL_DAYS}>All days</NativeSelectOption>
          </NativeSelect>
        </span>
        <FilterChip label="All" count={counts?.all} pressed={who === null} onClick={() => props.onWho(null)} />
        {(['operator', 'system', 'tradingview'] as const).map((actor) => (
          <FilterChip key={actor} label={whoWord(actor)} count={counts?.[actor]} pressed={who === actor} onClick={() => props.onWho(actor)} />
        ))}
        <span className="inline-flex items-center gap-1.5">
          <ListFilterIcon aria-hidden="true" className="size-3.5 text-muted-foreground" />
          <NativeSelect aria-label="Kind" value={kind ?? ''} onChange={(e) => props.onKind((e.target.value || null) as AuditKind | null)}>
            <NativeSelectOption value="">All kinds</NativeSelectOption>
            {AUDIT_KINDS.map((k) => (
              <NativeSelectOption key={k.value} value={k.value}>
                {k.label}
              </NativeSelectOption>
            ))}
          </NativeSelect>
        </span>
        <span className="flex-1" />
        <span className="text-muted-foreground">Kept as written: entries are never changed or deleted</span>
      </div>
      {error && !page ? (
        <ErrorState error={error} what="Could not read the audit log" onRetry={props.onRetry} className="mx-4 mb-4" />
      ) : !page ? (
        <div className="flex flex-col gap-3 px-4 pb-4" aria-busy="true" aria-label="Loading">
          {Array.from({ length: 6 }, (_, i) => (
            <Skeleton key={i} className="h-3" style={{ width: `${[96, 88, 92, 60, 94, 86][i]}%` }} />
          ))}
        </div>
      ) : page.rows.length === 0 ? (
        <Empty className="border-t py-6">
          <EmptyHeader>
            <EmptyMedia variant="icon">
              <ScrollTextIcon />
            </EmptyMedia>
            <EmptyTitle>{who || kind ? 'No entries match the filters' : allDays ? 'No audit entries yet' : day === today ? 'No audit entries today yet' : `No audit entries on ${dayWords(day, today)}`}</EmptyTitle>
            <EmptyDescription>
              {who || kind ? 'Pick All and All kinds to see every entry of this day.' : 'Each message, decision and change you make is written here as it happens. Other days are in the day picker.'}
            </EmptyDescription>
          </EmptyHeader>
        </Empty>
      ) : (
        <>
          <TableScroll>
            <Table aria-label="Audit log">
              <TableHeader className={STICKY_HEAD}>
                <TableRow className="hover:bg-transparent">
                  <TableHead className="w-30 pl-4">Time</TableHead>
                  <TableHead className="w-28">Who</TableHead>
                  <TableHead className="w-52">What</TableHead>
                  <TableHead className="w-16">Mode</TableHead>
                  <TableHead className="w-18">Decision</TableHead>
                  <TableHead className="pr-4">Details</TableHead>
                </TableRow>
              </TableHeader>
              <TableBody>
                {page.rows.map((row) => (
                  <AuditLine key={row.audit_id} row={row} allDays={allDays} onChain={props.onChain} />
                ))}
              </TableBody>
            </Table>
          </TableScroll>
          <Pager page={page.page} pageRows={page.page_rows} total={page.total} onPage={props.onPage} />
        </>
      )}
    </div>
  )
}
