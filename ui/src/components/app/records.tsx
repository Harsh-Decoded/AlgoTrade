// Pieces the records screens share (brief ALG-8b A3, A4, A6; part 9b A1, A2; approved previews
// docs/design/screens/positions, orders-and-trades and trade-history): a cell with a muted second line, the summary line,
// status chips with counts, the pager (100 rows a page), sortable column heads, the day picker and run filter, the Mode
// filter, a run's name with its mode that opens it on Running strategies and a decision number that shows only its rows,
// the table's scroll area with a sticky head, the database-down banner, the loading cards and the state of Live picked
// before any run went live. Colours only through the theme's variables.
import { useLocation, useNavigate } from '@tanstack/react-router'
import { ArrowDownIcon, ArrowUpIcon, CalendarIcon, ChevronLeftIcon, ChevronRightIcon, CirclePlusIcon, DatabaseIcon, LayersIcon, ListFilterIcon, UsersIcon } from 'lucide-react'
import { useEffect, useRef, type ReactNode } from 'react'
import { AlertDescription, AlertTitle } from '@/components/ui/alert'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardHeader } from '@/components/ui/card'
import { Empty, EmptyContent, EmptyDescription, EmptyHeader, EmptyMedia, EmptyTitle } from '@/components/ui/empty'
import { NativeSelect, NativeSelectOption } from '@/components/ui/native-select'
import { Skeleton } from '@/components/ui/skeleton'
import { TableHead } from '@/components/ui/table'
import { LIVE_PRESSED, ModeBadge } from './badges'
import { Segmented } from './segmented'
import { DangerAlert } from './surfaces'
import { brand } from '@/lib/brand'
import type { RunCard, RunName, SortBy, TradingMode } from '@/lib/engine/types'
import { decisionRef } from '@/lib/engine/words'
import { fmtDate, fmtInt, fmtShortDate, fmtTime, istDay } from '@/lib/format'
import { usePref } from '@/lib/prefs'
import { cn } from '@/lib/utils'

export const NUMBER = 'text-right font-mono tabular-nums'

/** A cell's value with a muted line under it ("D-5092 · trade 4", "1,755 units", "best bid"). */
export function TwoLine({ children, sub, className }: { children: ReactNode; sub?: ReactNode; className?: string }) {
  return (
    <span className={cn('flex flex-col', className)}>
      <span>{children}</span>
      {sub !== undefined && sub !== null && sub !== '' && <span className="text-[11px] leading-tight text-muted-foreground">{sub}</span>}
    </span>
  )
}

/** A number in the summary line, bold; its tone when it needs a look. */
export function Count({ n, tone }: { n: number; tone?: 'ok' | 'warn' | 'bad' }) {
  if (n === 0) return <>0</>
  return <b className={cn('font-medium text-foreground', tone === 'ok' && 'text-success', tone === 'warn' && 'text-warning', tone === 'bad' && 'text-destructive')}>{fmtInt(n)}</b>
}

/** The line of totals over a list (rules C5, D3, E5). */
export function SummaryLine({ label, items }: { label: string; items: ReactNode[] }) {
  return (
    <div aria-label={label} className="flex flex-wrap gap-x-3.5 gap-y-1 px-4 pb-2.5 text-muted-foreground">
      {items.map((item, i) => (
        <span key={i}>{item}</span>
      ))}
    </div>
  )
}

/** A filter chip with its count (Orders' statuses, rule C5). */
export function FilterChip({ label, count, pressed, onClick }: { label: string; count?: number; pressed: boolean; onClick: () => void }) {
  return (
    <button
      type="button"
      aria-pressed={pressed}
      onClick={onClick}
      className={cn(
        'inline-flex h-6.5 items-center gap-1.5 rounded-full border px-2.5 whitespace-nowrap text-muted-foreground outline-none hover:text-foreground focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50',
        pressed && 'border-primary/50 bg-primary/12 font-medium text-foreground',
      )}
    >
      {label}
      {count !== undefined && <span className="font-mono text-[11px]">{fmtInt(count)}</span>}
    </button>
  )
}

/** The rows a list shows at a time (rule A4). */
export const PAGE_ROWS = 100

/** "1–100 of 240" with the previous and next page; "13 of 13" when one page holds them all. */
export function Pager({ page, pageRows, total, onPage }: { page: number; pageRows: number; total: number; onPage: (page: number) => void }) {
  const first = page * pageRows + 1
  const last = Math.min(total, (page + 1) * pageRows)
  const words = total <= pageRows ? `${fmtInt(total)} of ${fmtInt(total)}` : `${fmtInt(first)}–${fmtInt(last)} of ${fmtInt(total)}`
  return (
    <div className="flex items-center justify-end gap-2 border-t px-4 py-2 text-[11px] text-muted-foreground">
      <span>{words}</span>
      <Button variant="ghost" size="icon-xs" aria-label="Previous page" disabled={page === 0} onClick={() => onPage(page - 1)}>
        <ChevronLeftIcon />
      </Button>
      <Button variant="ghost" size="icon-xs" aria-label="Next page" disabled={last >= total} onClick={() => onPage(page + 1)}>
        <ChevronRightIcon />
      </Button>
    </div>
  )
}

/** How a list is sorted: newest first unless a column was picked (rule A4). */
export type Sorting = { sort: SortBy; ascending: boolean }

export const NEWEST_FIRST: Sorting = { sort: 'time', ascending: false }

/** A column picked for the first time: runs in their order, times and figures largest or newest first. */
const FIRST_ASCENDING: Partial<Record<SortBy, boolean>> = { run: true }

/** The next sorting when a column head is clicked: the other way round when it is the column in use. */
export function nextSorting(current: Sorting, by: SortBy): Sorting {
  if (current.sort === by) return { sort: by, ascending: !current.ascending }
  return { sort: by, ascending: FIRST_ASCENDING[by] ?? false }
}

/** A column head that sorts the list (rule A4), with its direction said in words to screen readers. */
export function SortHead({ by, sorting, onSort, children, className, align = 'left' }: { by: SortBy; sorting: Sorting; onSort: (s: Sorting) => void; children: ReactNode; className?: string; align?: 'left' | 'right' }) {
  const active = sorting.sort === by
  const Arrow = sorting.ascending ? ArrowUpIcon : ArrowDownIcon
  return (
    <TableHead className={cn(align === 'right' && 'text-right', className)} aria-sort={active ? (sorting.ascending ? 'ascending' : 'descending') : 'none'}>
      <button type="button" onClick={() => onSort(nextSorting(sorting, by))} className={cn('inline-flex items-center gap-1 rounded-sm font-medium outline-none hover:text-primary focus-visible:ring-2 focus-visible:ring-ring/30', align === 'right' && 'flex-row-reverse')}>
        {children}
        {active && <Arrow aria-hidden="true" className="size-3 text-muted-foreground" />}
      </button>
    </TableHead>
  )
}

/** A list's scroll area: its head stays at the top while its 100 rows scroll (rule A4). */
export function TableScroll({ children, className }: { children: ReactNode; className?: string }) {
  return <div className={cn('max-h-[70vh] overflow-auto [&>[data-slot=table-container]]:overflow-visible', className)}>{children}</div>
}

export const STICKY_HEAD = 'sticky top-0 z-10 bg-card shadow-[inset_0_-1px_0_var(--border)]'

/** A record list's row: its cells packed close, as the approved previews show them (many rows on one screen). */
export const RECORD_ROW = '[&>td]:py-1'

/** The trading days a records list can show: weekdays from the account's first run to today, newest first. */
export function dayOptions(first: string | null, today: string): string[] {
  const days: string[] = []
  const end = Date.parse(`${today}T00:00:00Z`)
  const start = first ? Math.min(Date.parse(`${first}T00:00:00Z`), end) : end
  if (Number.isNaN(end) || Number.isNaN(start)) return today ? [today] : []
  for (let t = end; t >= start; t -= 86_400_000) {
    const weekday = new Date(t).getUTCDay()
    if (t === end || (weekday !== 0 && weekday !== 6)) days.push(new Date(t).toISOString().slice(0, 10))
  }
  return days
}

/** The first day an account's records can have: its first run's start (IST). */
export function firstDay(runs: RunCard[], accountId: string | null): string | null {
  const days = runs.filter((r) => r.account_id === accountId).map((r) => istDay(r.started_at)).filter((d): d is string => d !== null)
  return days.length ? days.reduce((a, b) => (a < b ? a : b)) : null
}

/** "Today · Tue 15 Dec", "Mon 14 Dec 2026". */
export const dayWords = (day: string, today: string) => (day === today ? `Today · ${fmtShortDate(day)}` : fmtDate(day))

/** The day picker of Orders and Trades (rules C5, D4): today first. */
export function DayPicker({ days, value, today, onChange, label = 'Day' }: { days: string[]; value: string; today: string; onChange: (day: string) => void; label?: string }) {
  return (
    <span className="inline-flex items-center gap-1.5">
      <CalendarIcon aria-hidden="true" className="size-3.5 text-muted-foreground" />
      <NativeSelect aria-label={label} value={value} onChange={(e) => onChange(e.target.value)}>
        {days.map((day) => (
          <NativeSelectOption key={day} value={day}>
            {label === 'Day' ? dayWords(day, today) : `${label} ${fmtShortDate(day)}`}
          </NativeSelectOption>
        ))}
      </NativeSelect>
    </span>
  )
}

/** The run filter: every run of the account, stopped ones too (their records stay). */
export function RunFilter({ runs, value, onChange }: { runs: RunName[]; value: string | null; onChange: (runId: string | null) => void }) {
  return (
    <span className="inline-flex items-center gap-1.5">
      <ListFilterIcon aria-hidden="true" className="size-3.5 text-muted-foreground" />
      <NativeSelect aria-label="Run" value={value ?? ''} onChange={(e) => onChange(e.target.value || null)}>
        <NativeSelectOption value="">All runs</NativeSelectOption>
        {runs.map((run) => (
          <NativeSelectOption key={run.run_id} value={run.run_id}>
            {run.stopped ? `${run.label} (stopped)` : run.label}
          </NativeSelectOption>
        ))}
      </NativeSelect>
    </span>
  )
}

/** A run's name: opens the run on Running strategies (rule A6). */
export function RunLink({ label, onOpen, className }: { label: string; onOpen: () => void; className?: string }) {
  return (
    <button type="button" onClick={onOpen} title={`Open ${label} on Running strategies`} className={cn('rounded-sm text-left text-primary outline-none hover:underline focus-visible:ring-2 focus-visible:ring-ring/30', className)}>
      {label}
    </button>
  )
}

/** A run's name with the mode its row was made in (9b A1): LIVE in purple, PAPER dashed. */
export function RunWithMode({ label, mode, onOpen }: { label: string; mode: TradingMode; onOpen: () => void }) {
  return (
    <span className="inline-flex items-center gap-1.5 whitespace-nowrap">
      <RunLink label={label} onOpen={onOpen} />
      <ModeBadge mode={mode} size="xs" />
    </span>
  )
}

/** The Mode filter's choices (9b A2): both modes, or one. */
export type ModeFilter = 'all' | TradingMode

const MODE_FILTERS: readonly ModeFilter[] = ['all', 'live', 'paper']
export const isModeFilter = (v: unknown): v is ModeFilter => typeof v === 'string' && (MODE_FILTERS as readonly string[]).includes(v)

/** The query's mode for a filter: none for All. */
export const modeQuery = (filter: ModeFilter): { mode?: TradingMode } => (filter === 'all' ? {} : { mode: filter })

/** The Mode filter at a records screen's top right (9b A2): All, Live (pressed in the live colour), Paper. */
export function ModePicker({ value, onChange }: { value: ModeFilter; onChange: (mode: ModeFilter) => void }) {
  return (
    <span className="inline-flex items-center gap-2">
      <span className="text-muted-foreground">Mode</span>
      <Segmented<ModeFilter>
        label="Mode"
        value={value}
        options={[
          { value: 'all', label: 'All' },
          { value: 'live', label: 'Live', className: LIVE_PRESSED },
          { value: 'paper', label: 'Paper' },
        ]}
        onChange={onChange}
      />
    </span>
  )
}

/** 9b A2: Live picked before any run of the account went live: how a run goes live, and where the paper rows are. */
export function NoLiveRun({ accountName, paperRows, onNewRun, className }: { accountName: string; paperRows: string; onNewRun: () => void; className?: string }) {
  return (
    <Empty className={cn('py-6', className)}>
      <EmptyHeader>
        <EmptyMedia variant="icon">
          <LayersIcon />
        </EmptyMedia>
        <EmptyTitle>No live run on {accountName} yet</EmptyTitle>
        <EmptyDescription>
          A run trades live once live trading is on (the switch in the header) and the run is started with Mode Live on New strategy run, with 1 lot first. {paperRows} show with All or Paper.
        </EmptyDescription>
      </EmptyHeader>
      <EmptyContent>
        <Button onClick={onNewRun}>
          <CirclePlusIcon data-icon="inline-start" />
          New strategy run
        </Button>
      </EmptyContent>
    </Empty>
  )
}

/** Whether the account has had a live run (9b A2): one is live now, or its records already hold live rows. */
export const hasLiveRun = (runs: Pick<RunName, 'mode'>[], liveRows = false) => liveRows || runs.some((r) => r.mode === 'live')

/** A decision number: shows only that decision's rows (rule A6). */
export function DecisionLink({ id, onPick }: { id: number; onPick?: (id: number) => void }) {
  if (!onPick) return <span className="font-mono">{decisionRef(id)}</span>
  return (
    <button type="button" onClick={() => onPick(id)} title={`Show only ${decisionRef(id)}`} className="rounded-sm font-mono text-primary outline-none hover:underline focus-visible:ring-2 focus-visible:ring-ring/30">
      {decisionRef(id)}
    </button>
  )
}

/** The banner while the database is not reachable (rule A4): the last rows stay, dimmed. */
export function DatabaseDown({ since, body }: { since: string | null; body: string }) {
  return (
    <DangerAlert role="alert">
      <DatabaseIcon />
      <AlertTitle>The database is not reachable{since ? `: not updating since ${fmtTime(since)}` : ''}</AlertTitle>
      <AlertDescription>
        {body} {brand.product} tries again every 5 seconds.
      </AlertDescription>
    </DangerAlert>
  )
}

/** Grey bars in the shape of a card's list, never zeros (rule A4). */
export function LoadingCard({ rows }: { rows: number }) {
  return (
    <Card className="gap-3" aria-busy="true" aria-label="Loading">
      <CardHeader>
        <Skeleton className="h-4 w-40" />
      </CardHeader>
      <CardContent className="flex flex-col gap-3">
        {Array.from({ length: rows }, (_, i) => (
          <Skeleton key={i} className="h-3" style={{ width: `${[96, 88, 92, 60, 94, 86][i % 6]}%` }} />
        ))}
      </CardContent>
    </Card>
  )
}

/** A records screen with no client account picked: where to add one. */
export function NoAccount({ title, onAccounts }: { title: string; onAccounts: () => void }) {
  return (
    <div className="mx-auto flex w-full max-w-[1440px] flex-col gap-4 p-4">
      <Card>
        <Empty className="py-6">
          <EmptyHeader>
            <EmptyMedia variant="icon">
              <UsersIcon />
            </EmptyMedia>
            <EmptyTitle>No client account yet</EmptyTitle>
            <EmptyDescription>{title} are kept per client account. Add the account on Client accounts first.</EmptyDescription>
          </EmptyHeader>
          <EmptyContent>
            <Button onClick={onAccounts}>
              <CirclePlusIcon data-icon="inline-start" />
              Client accounts
            </Button>
          </EmptyContent>
        </Empty>
      </Card>
    </div>
  )
}

const isObject = (v: unknown): v is Record<string, unknown> => typeof v === 'object' && v !== null && !Array.isArray(v)

/**
 * A records screen's filters and sorting, remembered on this computer (rule A4): each field read back only when it is
 * one the screen knows, otherwise its default.
 */
export function useScreenPrefs<T extends Record<string, unknown>>(key: string, fallback: T, valid: { [K in keyof T]: (v: unknown) => boolean }): [T, (next: Partial<T>) => void] {
  const [raw, write] = usePref<Record<string, unknown>>(`records.${key}`, {}, isObject)
  const value = { ...fallback }
  for (const name of Object.keys(fallback) as (keyof T)[]) {
    if (name in raw && valid[name](raw[name as string])) value[name] = raw[name as string] as T[keyof T]
  }
  return [value, (next) => write({ ...value, ...next })]
}

const SORTS: readonly SortBy[] = ['time', 'run', 'latency', 'price', 'entry', 'pnl', 'points']
export const isSortBy = (v: unknown): v is SortBy => typeof v === 'string' && (SORTS as readonly string[]).includes(v)
export const isBoolean = (v: unknown): v is boolean => typeof v === 'boolean'
export const isRunId = (v: unknown): v is string | null => v === null || typeof v === 'string'

/** A decision opened from another screen (Trade history's decision numbers): its day, number and run. */
export type DecisionLinkTarget = { day: string; decisionId: number; runId: string | null }

const DAY_TEXT = /^\d{4}-\d{2}-\d{2}$/

/** The decision a link names ("/orders?day=2026-12-15&decision=5092&run=…"), or null. */
export function linkedDecision(search: Record<string, unknown>): DecisionLinkTarget | null {
  const day = typeof search.day === 'string' && DAY_TEXT.test(search.day) ? search.day : null
  const raw = search.decision
  const decisionId = typeof raw === 'number' && Number.isSafeInteger(raw) && raw > 0 ? raw : typeof raw === 'string' && /^\d{1,15}$/.test(raw) ? Number(raw) : null
  if (day === null || decisionId === null) return null
  return { day, decisionId, runId: typeof search.run === 'string' && search.run !== '' ? search.run : null }
}

/**
 * A records screen opened on one decision from another screen (rule A6): the link is taken once, after the render that
 * shows it, and the URL is cleared, as Running strategies takes a run.
 */
export function useDecisionLink(path: string, onLink: (target: DecisionLinkTarget) => void) {
  const navigate = useNavigate()
  const search = useLocation({ select: (l) => l.search as Record<string, unknown> })
  const target = linkedDecision(search)
  const key = target ? `${target.day}/${target.decisionId}/${target.runId ?? ''}` : null
  const taken = useRef<string | null>(null)
  useEffect(() => {
    if (key === null || target === null) {
      taken.current = null
      return
    }
    if (taken.current === key) return
    taken.current = key
    onLink(target)
    void navigate({ to: path, search: {}, replace: true })
  }, [key, target, onLink, navigate, path])
}
