// Orders (brief ALG-8b C1-C5, A1-A6; part 9b C1-C5, A1-A3; approved previews docs/design/screens/orders-and-trades):
// every order sent for the header's client account on one IST trading day, paper and live together, each with its mode,
// one row per child order and try, newest first, 100 a page; its run, decision and trade, what it was for, the order (a
// live limit with where its price came from, a market order stored before ALG-23, or a paper order at the best bid or
// ask), its status (a live one in the broker's terms, with the broker's order number and its words), the price it
// filled at and its latency, amber above the 500 ms target with why, and a live order's answer time. Above them, the
// openings that sent no order. A decision number shows only that decision's orders; the Mode filter shows one mode.
// Read-only (rule A2): these rows come from what the app stored, and the screen never calls the broker (9b A5).
import { ClipboardListIcon, XIcon } from 'lucide-react'
import { useState } from 'react'
import { Button } from '@/components/ui/button'
import { Card, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'
import { Empty, EmptyDescription, EmptyHeader, EmptyMedia, EmptyTitle } from '@/components/ui/empty'
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from '@/components/ui/table'
import { StatusBadge } from '@/components/app/badges'
import { WholeChainButton, chainHref } from '@/components/app/chainLink'
import { PageHeader } from '@/components/app/data'
import {
  Count,
  DatabaseDown,
  DayPicker,
  DecisionLink,
  FilterChip,
  LoadingCard,
  ModePicker,
  NEWEST_FIRST,
  NoAccount,
  NoLiveRun,
  Pager,
  RECORD_ROW,
  RunFilter,
  RunWithMode,
  STICKY_HEAD,
  SortHead,
  SummaryLine,
  TableScroll,
  TwoLine,
  dayOptions,
  dayWords,
  firstDay,
  hasLiveRun,
  isBoolean,
  isModeFilter,
  isRunId,
  isSortBy,
  modeQuery,
  useDecisionLink,
  useScreenPrefs,
  type ModeFilter,
  type Sorting,
} from '@/components/app/records'
import {
  LEG_WORD,
  childWords,
  decisionFacts,
  filledPriceSub,
  isFailedOrder,
  isSlow,
  latencySub,
  latencyWords,
  notSentWords,
  orderSideWord,
  orderStatus,
  ordersAfterCount,
  orderTypeWords,
  tryWords,
} from '@/components/app/recordWords'
import { ErrorState } from '@/components/app/states'
import { useToday } from '@/hooks/use-today'
import { usePickedAccount } from '@/lib/engine/accounts'
import { useHealth } from '@/lib/engine/health'
import { useOrders } from '@/lib/engine/records'
import { useRuns } from '@/lib/engine/runs'
import type { DayQuery, NotSent, OrderStatusFilter, OrdersPage as OrdersPageData, RunOrderRow } from '@/lib/engine/types'
import { decisionRef } from '@/lib/engine/words'
import { fmtClockMs, fmtInt, fmtPrice } from '@/lib/format'
import { cn } from '@/lib/utils'
import { workspace } from '@/workspace/controller'

export type StatusFilter = 'all' | OrderStatusFilter

const CHIPS: { status: StatusFilter; label: string; count: (s: OrdersPageData['summary']) => number }[] = [
  { status: 'all', label: 'All', count: (s) => s.orders },
  { status: 'open', label: 'Open', count: (s) => s.open },
  { status: 'filled', label: 'Filled', count: (s) => s.filled },
  { status: 'part_filled', label: 'Part-filled', count: (s) => s.part_filled },
  { status: 'not_filled', label: 'Not filled', count: (s) => s.not_filled },
  { status: 'cancelled', label: 'Cancelled', count: (s) => s.cancelled },
  { status: 'rejected', label: 'Rejected', count: (s) => s.rejected },
  { status: 'not_found', label: 'Not found', count: (s) => s.not_found },
]

const STATUS_WORD: Record<StatusFilter, string> = {
  all: '',
  open: 'open ',
  filled: 'filled ',
  part_filled: 'part-filled ',
  not_filled: 'not filled ',
  cancelled: 'cancelled ',
  rejected: 'rejected ',
  not_found: 'not found ',
}

function OrderLine({ row, onOpenRun, onDecision }: { row: RunOrderRow; onOpenRun: (runId: string) => void; onDecision: (id: number) => void }) {
  const status = orderStatus(row)
  const slow = isSlow(row.latency_us)
  const order = orderTypeWords(row)
  const nth = tryWords(row)
  return (
    <TableRow className={cn(RECORD_ROW, isFailedOrder(row) && 'text-destructive')}>
      <TableCell className="pl-4 font-mono">{fmtClockMs(row.sent_at)}</TableCell>
      <TableCell>
        <TwoLine
          sub={
            <>
              <DecisionLink id={row.decision_id} onPick={onDecision} />
              {row.trade !== null && ` · trade ${row.trade}`}
            </>
          }
        >
          <RunWithMode label={row.run_label} mode={row.mode} onOpen={() => onOpenRun(row.run_id)} />
        </TwoLine>
      </TableCell>
      <TableCell className="whitespace-normal">{row.what_for}</TableCell>
      <TableCell className="font-mono">{row.contract}</TableCell>
      <TableCell>
        <span className={row.side === 'buy' ? 'text-success' : 'text-destructive'}>{orderSideWord(row.side)}</span>
      </TableCell>
      <TableCell className="text-right">
        <TwoLine sub={`${fmtInt(row.units)} units`}>
          <span className="font-mono">{fmtInt(row.lots)}</span>
        </TwoLine>
      </TableCell>
      <TableCell>
        <TwoLine sub={nth && (nth.strong ? <b className="font-medium text-foreground">{nth.text}</b> : nth.text)}>{childWords(row)}</TwoLine>
      </TableCell>
      <TableCell>
        <TwoLine sub={order.sub}>
          {order.main}
          {order.price !== null && <span className="font-mono"> {fmtPrice(order.price)}</span>}
        </TwoLine>
      </TableCell>
      <TableCell className="min-w-[150px] whitespace-normal">
        <TwoLine sub={status.sub}>
          <StatusBadge tone={status.tone}>{status.word}</StatusBadge>
        </TwoLine>
      </TableCell>
      <TableCell className="text-right">
        {row.price === null ? (
          <span className="text-muted-foreground">—</span>
        ) : (
          <TwoLine sub={filledPriceSub(row)}>
            <span className="font-mono">{fmtPrice(row.price)}</span>
          </TwoLine>
        )}
      </TableCell>
      <TableCell className="max-w-[136px] min-w-[104px] pr-4 text-right whitespace-normal">
        <TwoLine sub={latencySub(row)}>
          <span className={cn('font-mono', slow && 'text-warning')}>{latencyWords(row.latency_us)}</span>
        </TwoLine>
      </TableCell>
    </TableRow>
  )
}

/** Rule C4: an opening that sent no order, with the run, decision, what it was for and why. */
function NotSentLine({ row, onOpenRun, onDecision }: { row: NotSent; onOpenRun: (runId: string) => void; onDecision: (id: number) => void }) {
  const words = notSentWords(row)
  return (
    <div className="grid grid-cols-[6.5rem_14rem_minmax(0,1fr)_auto] items-center gap-2.5 border-t px-4 py-2 first:border-t-0">
      <span className="font-mono">{fmtClockMs(row.at)}</span>
      <TwoLine
        sub={
          <>
            <DecisionLink id={row.decision_id} onPick={onDecision} /> · {row.what_for}
          </>
        }
      >
        <RunWithMode label={row.run_label} mode={row.mode} onOpen={() => onOpenRun(row.run_id)} />
      </TwoLine>
      <span className="flex flex-wrap items-center gap-1.5">
        <StatusBadge tone={words.tone}>{words.word}</StatusBadge>
        <span>
          {words.why}
          {words.missing && (
            <>
              : <b className="font-medium">{words.missing}</b>
            </>
          )}
        </span>
      </span>
      <span className="text-muted-foreground">{words.after}</span>
    </div>
  )
}

function summaryItems(page: OrdersPageData, onDecision: (id: number) => void) {
  if (page.decision) return decisionFacts(page.decision)
  const s = page.summary
  const items = [
    <>
      <Count n={s.orders} /> {ordersAfterCount(s)}
    </>,
    <>
      <Count n={s.filled} /> filled
    </>,
    <>
      <Count n={s.part_filled} tone="warn" /> part-filled
    </>,
    <>
      <Count n={s.open} tone="warn" /> open
    </>,
    <>
      <Count n={s.not_filled} tone="bad" /> not filled
    </>,
    <>
      <Count n={s.cancelled} /> cancelled
    </>,
    <>
      <Count n={s.rejected} tone="bad" /> rejected
    </>,
    <>
      <Count n={s.not_found} tone="bad" /> not found
    </>,
  ]
  if (s.sent_nothing > 0) {
    items.push(
      <>
        <Count n={s.sent_nothing} tone="bad" /> {s.sent_nothing === 1 ? 'opening' : 'openings'} sent nothing
      </>,
    )
  }
  if (s.orders > 0) {
    const slowest = s.slowest && isSlow(s.slowest.latency_us) ? s.slowest : null
    items.push(
      <>
        <Count n={s.within_target} /> of {fmtInt(s.orders)} within the 500 ms target
        {slowest && (
          <>
            ; slowest <b className="font-medium text-warning">{latencyWords(slowest.latency_us)}</b> (<DecisionLink id={slowest.decision_id} onPick={onDecision} />
            ’s {LEG_WORD[slowest.leg]}
            {slowest.why ? `: ${slowest.why}` : ''})
          </>
        )}
      </>,
    )
  }
  return items
}

export type OrdersScreenProps = {
  page?: OrdersPageData
  error: unknown
  accountName: string
  /** the days the picker offers, newest first */
  days: string[]
  day: string
  today: string
  runId: string | null
  status: StatusFilter
  mode: ModeFilter
  sorting: Sorting
  dbDown: boolean
  dbSince: string | null
  onDay: (day: string) => void
  onRun: (runId: string | null) => void
  onStatus: (status: StatusFilter) => void
  onMode: (mode: ModeFilter) => void
  onDecision: (decisionId: number | null) => void
  onPage: (page: number) => void
  onSort: (sorting: Sorting) => void
  onOpenRun: (runId: string) => void
  /** the picked decision's whole chain on Logs and alerts (brief ALG-8c C4) */
  onChain: (decisionId: number) => void
  onRetry: () => void
  /** 9b A2: Live picked before any run went live */
  onNewRun: () => void
}

/** The page without its data sources, so every state can be drawn from plain values (tests). */
export function OrdersScreen(props: OrdersScreenProps) {
  const { page, error, accountName, days, day, today, runId, status, mode, sorting, dbDown, dbSince, onDay, onRun, onStatus, onMode, onDecision, onPage, onSort, onOpenRun, onChain, onRetry, onNewRun } = props
  const picked = page?.decision ?? null
  const modeWord = mode === 'all' ? '' : `${mode} `
  return (
    <div className="mx-auto flex w-full max-w-[1440px] flex-col gap-4 p-4">
      {dbDown && page && <DatabaseDown since={dbSince} body="The last rows stay, dimmed. No order is sent while it is down (every order is written before it goes)." />}
      <PageHeader
        title="Orders"
        description={`Every order sent for ${accountName}, paper and live, with its status, child, try and latency (from the message or timer to sending). Times IST.`}
        actions={<ModePicker value={mode} onChange={onMode} />}
      />
      {!page && !error && <LoadingCard rows={8} />}
      {!page && error !== null && error !== undefined && <ErrorState error={error} what="Could not read the orders" onRetry={onRetry} className="w-auto" />}
      {page && (
        <div className={cn('flex flex-col gap-4', dbDown && 'opacity-60')}>
          {!picked && page.sent_nothing.length > 0 && (
            <Card className="gap-2 pb-1">
              <CardHeader>
                <CardTitle>Openings that sent no order</CardTitle>
                <CardDescription>A run decided to open but nothing went out; the run’s event log has the rest.</CardDescription>
              </CardHeader>
              <div className="flex flex-col">
                {page.sent_nothing.map((row) => (
                  <NotSentLine key={`${row.decision_id}:${row.run_id}:${row.at}`} row={row} onOpenRun={onOpenRun} onDecision={onDecision} />
                ))}
              </div>
            </Card>
          )}
          <Card className="gap-3 pb-0">
            <CardHeader>
              <CardTitle>{picked ? `Orders of ${decisionRef(picked.decision_id)}` : 'Orders'}</CardTitle>
              <CardDescription>
                One row per child order and try, newest first. A live order shows the broker’s order number and its states as the broker reported them; paper orders fill at once at the best bid or ask.
              </CardDescription>
            </CardHeader>
            <div className="flex flex-wrap items-center gap-2 px-4">
              <DayPicker days={days} value={day} today={today} onChange={onDay} />
              <RunFilter runs={page.runs} value={runId} onChange={onRun} />
              <span className="flex flex-wrap gap-1" role="group" aria-label="Status">
                {CHIPS.map((chip) => (
                  <FilterChip key={chip.status} label={chip.label} count={chip.count(page.summary)} pressed={status === chip.status} onClick={() => onStatus(chip.status)} />
                ))}
              </span>
              <span className="flex-1" />
              {picked && (
                <>
                  <WholeChainButton id={picked.decision_id} onOpen={onChain} />
                  <Button variant="ghost" size="sm" onClick={() => onDecision(null)}>
                    <XIcon data-icon="inline-start" />
                    Show all orders
                  </Button>
                </>
              )}
            </div>
            <SummaryLine label="Orders summary" items={summaryItems(page, onDecision)} />
            {page.rows.length === 0 && mode === 'live' && !hasLiveRun(page.runs) ? (
              <NoLiveRun accountName={accountName} paperRows="Paper orders" onNewRun={onNewRun} className="border-t" />
            ) : page.rows.length === 0 ? (
              <Empty className="border-t py-6">
                <EmptyHeader>
                  <EmptyMedia variant="icon">
                    <ClipboardListIcon />
                  </EmptyMedia>
                  <EmptyTitle>
                    {status !== 'all' || runId
                      ? `No ${STATUS_WORD[status]}${modeWord}orders ${day === today ? 'today' : `on ${dayWords(day, today)}`} for this filter`
                      : day === today
                        ? `No ${modeWord}orders today yet`
                        : `No ${modeWord}orders on ${dayWords(day, today)}`}
                  </EmptyTitle>
                  <EmptyDescription>
                    {day === today ? 'Orders show here as runs send them; the market opens at 09:15. Earlier days are in the day picker.' : `No ${modeWord}order was sent on this day. Other days are in the day picker.`}
                  </EmptyDescription>
                </EmptyHeader>
              </Empty>
            ) : (
              <>
                <TableScroll>
                  <Table aria-label="Orders">
                    <TableHeader className={STICKY_HEAD}>
                      <TableRow className="hover:bg-transparent">
                        <SortHead by="time" sorting={sorting} onSort={onSort} className="pl-4">
                          Sent IST
                        </SortHead>
                        <SortHead by="run" sorting={sorting} onSort={onSort}>
                          Run · decision
                        </SortHead>
                        <TableHead>For</TableHead>
                        <TableHead>Contract</TableHead>
                        <TableHead>Side</TableHead>
                        <TableHead className="text-right">Lots</TableHead>
                        <TableHead>Child · try</TableHead>
                        <TableHead>Order</TableHead>
                        <TableHead>Status</TableHead>
                        <TableHead className="text-right">Price</TableHead>
                        <SortHead by="latency" sorting={sorting} onSort={onSort} align="right" className="pr-4">
                          Latency
                        </SortHead>
                      </TableRow>
                    </TableHeader>
                    <TableBody>
                      {page.rows.map((row) => (
                        <OrderLine key={row.order_id} row={row} onOpenRun={onOpenRun} onDecision={onDecision} />
                      ))}
                    </TableBody>
                  </Table>
                </TableScroll>
                <Pager page={page.page} pageRows={page.page_rows} total={page.total} onPage={onPage} />
              </>
            )}
          </Card>
        </div>
      )}
    </div>
  )
}

const PAGE_PATH = '/orders'
const STATUSES: readonly StatusFilter[] = ['all', 'open', 'filled', 'part_filled', 'not_filled', 'cancelled', 'rejected', 'not_found']
const PREFS = { runId: null as string | null, status: 'all' as StatusFilter, mode: 'all' as ModeFilter, sort: NEWEST_FIRST.sort, ascending: NEWEST_FIRST.ascending }
const VALID = { runId: isRunId, status: (v: unknown) => typeof v === 'string' && (STATUSES as readonly string[]).includes(v), mode: isModeFilter, sort: isSortBy, ascending: isBoolean }

export function OrdersPage() {
  const today = useToday()
  const [account] = usePickedAccount()
  const accountId = account?.account_id ?? null
  const runs = useRuns((p) => p.runs).data ?? []
  const [prefs, setPrefs] = useScreenPrefs('orders', PREFS, VALID)
  const [day, setDay] = useState<string | null>(null)
  const [decisionId, setDecisionId] = useState<number | null>(null)
  const [page, setPage] = useState(0)
  const health = useHealth()
  // Trade history's decision numbers open here with that decision, its day and its run (rule A6)
  useDecisionLink(PAGE_PATH, (target) => {
    setDay(target.day === today ? null : target.day)
    setDecisionId(target.decisionId)
    setPage(0)
    if (target.runId !== null) setPrefs({ runId: target.runId, status: 'all', mode: 'all' })
  })
  const runId = prefs.runId && runs.some((r) => r.run_id === prefs.runId && r.account_id === accountId) ? prefs.runId : null
  const shownDay = day ?? today
  const query: DayQuery | null =
    accountId === null
      ? null
      : {
          accountId,
          day: shownDay,
          ...(runId ? { runId } : {}),
          ...(decisionId !== null ? { decisionId } : {}),
          ...(prefs.status !== 'all' ? { status: prefs.status } : {}),
          ...modeQuery(prefs.mode),
          page,
          sort: prefs.sort,
          ascending: prefs.ascending,
        }
  const q = useOrders(query)
  if (accountId === null) return <NoAccount title="Orders" onAccounts={() => workspace.open('/accounts')} />
  return (
    <OrdersScreen
      page={q.data}
      error={q.error}
      accountName={account?.name ?? 'the client account'}
      days={dayOptions(firstDay(runs, accountId), today)}
      day={shownDay}
      today={today}
      runId={runId}
      status={prefs.status}
      mode={prefs.mode}
      sorting={{ sort: prefs.sort, ascending: prefs.ascending }}
      dbDown={health?.database.state === 'down'}
      dbSince={health?.database.state === 'down' ? health.database.since : null}
      onDay={(next) => {
        setDay(next === today ? null : next)
        setDecisionId(null)
        setPage(0)
      }}
      onRun={(next) => {
        setPrefs({ runId: next })
        setPage(0)
      }}
      onStatus={(next) => {
        setPrefs({ status: next })
        setPage(0)
      }}
      onMode={(next) => {
        setPrefs({ mode: next })
        setPage(0)
      }}
      onDecision={(next) => {
        setDecisionId(next)
        setPage(0)
      }}
      onPage={setPage}
      onSort={(next) => {
        setPrefs({ sort: next.sort, ascending: next.ascending })
        setPage(0)
      }}
      onOpenRun={(runId) => workspace.openLink(`/running?run=${runId}`)}
      onChain={(decisionId) => workspace.openLink(chainHref(decisionId))}
      onRetry={() => void q.refetch()}
      onNewRun={() => workspace.open('/new-run')}
    />
  )
}
