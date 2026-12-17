// Trades (brief ALG-8b D1-D4, A1-A6; part 9b D1-D3, A1-A3; approved previews docs/design/screens/orders-and-trades):
// every fill on the header's client account on one IST trading day, paper and live together, each with its mode, newest
// first, 100 a page, each matched to the order it filled and how long after sending it filled. A paper fill keeps the
// quote it used (the paper ledger's best ask or bid, decision 0031); a live execution its exchange time and the broker's
// trade number, with the broker's order number, try and lots so far (one row per execution). A settlement at expiry and a
// position taken by Check positions are fills with no order (rule D2; 9b D2). A decision number shows only that
// decision's fills; the Mode filter shows one mode. Read-only: the rows come from what the app stored (9b A5).
import { ArrowLeftRightIcon, XIcon } from 'lucide-react'
import { useState, type ReactNode } from 'react'
import { Button } from '@/components/ui/button'
import { Card, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'
import { Empty, EmptyDescription, EmptyHeader, EmptyMedia, EmptyTitle } from '@/components/ui/empty'
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from '@/components/ui/table'
import { WholeChainButton, chainHref } from '@/components/app/chainLink'
import { PageHeader } from '@/components/app/data'
import {
  Count,
  DatabaseDown,
  DayPicker,
  DecisionLink,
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
  useScreenPrefs,
  type ModeFilter,
  type Sorting,
} from '@/components/app/records'
import { elapsedWords, fillSideWords, quoteWords } from '@/components/app/recordWords'
import { ErrorState } from '@/components/app/states'
import { useToday } from '@/hooks/use-today'
import { usePickedAccount } from '@/lib/engine/accounts'
import { useHealth } from '@/lib/engine/health'
import { useTrades } from '@/lib/engine/records'
import { useRuns } from '@/lib/engine/runs'
import type { DayQuery, TradeFillRow, TradesPage as TradesPageData } from '@/lib/engine/types'
import { decisionRef } from '@/lib/engine/words'
import { fmtClockMs, fmtInt, fmtPrice } from '@/lib/format'
import { cn } from '@/lib/utils'
import { workspace } from '@/workspace/controller'

const SIDE_COLOUR = { buy: 'text-success', sell: 'text-destructive', settled: 'text-foreground' } as const

/**
 * The order a fill filled (rule D1; 9b D1): a live execution's broker order with when it was sent, its try and, when the
 * order filled in parts, its lots so far ("2 of 5 lots", then "3 of 5 lots now"); a paper fill's child order.
 */
function orderWords(row: TradeFillRow): { main: ReactNode; sub: string } {
  if (row.order_id === null || row.sent_at === null) return { main: <span className="text-muted-foreground">no order</span>, sub: row.quote === 'taken' ? 'position taken' : 'settlement at expiry' }
  const sent = `sent ${fmtClockMs(row.sent_at)}`
  if (row.mode === 'paper') return { main: sent, sub: `child ${row.child ?? 1} of ${row.children ?? 1}${row.attempt !== null && row.attempt > 1 ? ' · 2nd try' : ''}` }
  const tried = row.attempt !== null && row.tries_at_most !== null ? ` · try ${fmtInt(row.attempt)} of ${fmtInt(row.tries_at_most)}` : ''
  const whole = row.execution === 1 && row.lots_so_far === row.order_lots
  const lots = !whole && row.lots_so_far !== null && row.order_lots !== null ? ` · ${fmtInt(row.lots_so_far)} of ${fmtInt(row.order_lots)} lots${row.execution !== null && row.execution > 1 ? ' now' : ''}` : ''
  const main = row.broker_order_id ? (
    <>
      broker <span className="font-mono">{row.broker_order_id}</span>
    </>
  ) : (
    'broker order'
  )
  return { main, sub: `${sent}${tried}${lots}` }
}

function FillLine({ row, onOpenRun, onDecision }: { row: TradeFillRow; onOpenRun: (runId: string) => void; onDecision: (id: number) => void }) {
  const side = fillSideWords(row.side)
  const quote = quoteWords(row)
  const order = orderWords(row)
  return (
    <TableRow className={RECORD_ROW}>
      <TableCell className="pl-4 font-mono">{fmtClockMs(row.filled_at)}</TableCell>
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
      <TableCell className="font-mono">{row.contract}</TableCell>
      <TableCell>
        <span className={SIDE_COLOUR[side.tone]}>{side.word}</span>
      </TableCell>
      <TableCell className="text-right">
        <TwoLine sub={`${fmtInt(row.units)} units`}>
          <span className="font-mono">{row.lots === null ? '—' : fmtInt(row.lots)}</span>
        </TwoLine>
      </TableCell>
      <TableCell className="text-right font-mono">{fmtPrice(row.price)}</TableCell>
      <TableCell>
        <TwoLine sub={quote.sub}>{quote.main}</TwoLine>
      </TableCell>
      <TableCell>
        <TwoLine sub={order.sub}>{order.main}</TwoLine>
      </TableCell>
      <TableCell className="pr-4 text-right font-mono">{row.after_sending_ms === null ? '—' : elapsedWords(row.after_sending_ms)}</TableCell>
    </TableRow>
  )
}

/** "1 fill", "2 settlements": a count with its noun, in its tone when it needs a look. */
const counted = (n: number, one: string, many: string, tone?: 'warn') => (
  <>
    <Count n={n} tone={tone} /> {n === 1 ? one : many}
  </>
)

/**
 * The summary line (rule D3; 9b D3). Paper alone reads as in 8b. With live fills: how many are the broker's executions,
 * each counted once by its trade number and each naming its order; the orders without a fill; the fills without an order.
 */
function summaryItems(page: TradesPageData, decisionId: number | null) {
  const s = page.summary
  const items: ReactNode[] = []
  if (decisionId !== null) items.push(<>Showing {decisionRef(decisionId)} only</>)
  if (s.live === 0) {
    const orders = s.orders + s.orders_without_fill
    items.push(
      s.settlements === 0 ? (
        <>
          {counted(s.fills, 'fill', 'fills')}
          {s.fills > 0 && (s.fills === 1 ? ', matched to its order' : ', each matched to its order')}
        </>
      ) : (
        <>
          <Count n={s.fills} /> fills: <Count n={s.matched} /> matched to their order, {counted(s.settlements, 'settlement', 'settlements')} at expiry
        </>
      ),
      <>
        <Count n={s.orders} /> of {fmtInt(orders)} {orders === 1 ? 'order' : 'orders'} filled
      </>,
      <>{counted(s.orders_without_fill, 'order without a fill', 'orders without a fill', 'warn')}</>,
      <>{counted(s.settlements, 'fill without an order (settlements at expiry)', 'fills without an order (settlements at expiry)')}</>,
    )
    return items
  }
  const executions = s.live - s.taken
  const paper = s.fills - s.live
  const allLive = paper === 0 && s.taken === 0
  items.push(
    allLive ? (
      <>
        {counted(executions, 'execution', 'executions')} for {counted(s.orders, 'order', 'orders')}, {executions === 1 ? 'counted once by its trade number' : 'each counted once by its trade number'}
      </>
    ) : (
      <>
        {counted(s.fills, 'fill', 'fills')}: {counted(executions, 'live execution', 'live executions')} with the broker’s trade numbers
        {s.taken > 0 && <>, {counted(s.taken, 'position taken from the broker', 'positions taken from the broker')}</>}
        {paper > 0 && (
          <>
            , <Count n={paper} /> paper
          </>
        )}
      </>
    ),
  )
  if (s.matched > 0) items.push(s.matched === 1 ? 'it names its order' : 'each names its order')
  items.push(allLive ? counted(s.orders_without_fill, 'order without an execution', 'orders without an execution', 'warn') : counted(s.orders_without_fill, 'order without a fill', 'orders without a fill', 'warn'))
  const without = s.settlements + s.taken
  const what = [s.settlements > 0 ? `${fmtInt(s.settlements)} at expiry` : null, s.taken > 0 ? `${fmtInt(s.taken)} taken by Check positions` : null].filter((w): w is string => w !== null)
  items.push(
    <>
      {counted(without, 'fill without an order', 'fills without an order')}
      {what.length > 0 && ` (${what.join(', ')})`}
    </>,
  )
  return items
}

export type TradesScreenProps = {
  page?: TradesPageData
  error: unknown
  accountName: string
  days: string[]
  day: string
  today: string
  runId: string | null
  decisionId: number | null
  mode: ModeFilter
  sorting: Sorting
  dbDown: boolean
  dbSince: string | null
  onDay: (day: string) => void
  onRun: (runId: string | null) => void
  onDecision: (decisionId: number | null) => void
  onMode: (mode: ModeFilter) => void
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
export function TradesScreen(props: TradesScreenProps) {
  const { page, error, accountName, days, day, today, runId, decisionId, mode, sorting, dbDown, dbSince, onDay, onRun, onDecision, onMode, onPage, onSort, onOpenRun, onChain, onRetry, onNewRun } = props
  const modeWord = mode === 'all' ? '' : `${mode} `
  const when = day === today ? 'today' : `on ${dayWords(day, today)}`
  return (
    <div className="mx-auto flex w-full max-w-[1440px] flex-col gap-4 p-4">
      {dbDown && page && <DatabaseDown since={dbSince} body="The last rows stay, dimmed." />}
      <PageHeader
        title="Trades"
        description={`Every fill on ${accountName}: paper fills from the paper ledger, live executions from the broker’s trade book, each matched to its order. Times IST.`}
        actions={<ModePicker value={mode} onChange={onMode} />}
      />
      {!page && !error && <LoadingCard rows={8} />}
      {!page && error !== null && error !== undefined && <ErrorState error={error} what="Could not read the trades" onRetry={onRetry} className="w-auto" />}
      {page && (
        <Card className={cn('gap-3 pb-0', dbDown && 'opacity-60')}>
          <CardHeader>
            <CardTitle>{decisionId !== null ? `Trades of ${decisionRef(decisionId)}` : 'Trades'}</CardTitle>
            <CardDescription>
              One row per fill, newest first, each with the order it filled. A live order filled in parts has one row per execution, with the broker’s trade number; paper fills come from the paper ledger at the best ask or bid.
            </CardDescription>
          </CardHeader>
          <div className="flex flex-wrap items-center gap-2 px-4">
            <DayPicker days={days} value={day} today={today} onChange={onDay} />
            <RunFilter runs={page.runs} value={runId} onChange={onRun} />
            <span className="flex-1" />
            {decisionId !== null && (
              <>
                <WholeChainButton id={decisionId} onOpen={onChain} />
                <Button variant="ghost" size="sm" onClick={() => onDecision(null)}>
                  <XIcon data-icon="inline-start" />
                  Show all fills
                </Button>
              </>
            )}
          </div>
          <SummaryLine label="Trades summary" items={summaryItems(page, decisionId)} />
          {page.rows.length === 0 && mode === 'live' && !hasLiveRun(page.runs) ? (
            <NoLiveRun accountName={accountName} paperRows="Paper fills" onNewRun={onNewRun} className="border-t" />
          ) : page.rows.length === 0 ? (
            <Empty className="border-t py-6">
              <EmptyHeader>
                <EmptyMedia variant="icon">
                  <ArrowLeftRightIcon />
                </EmptyMedia>
                <EmptyTitle>{runId ? `No ${modeWord}fills ${when} for this run` : day === today ? `No ${modeWord}fills today yet` : `No ${modeWord}fills on ${dayWords(day, today)}`}</EmptyTitle>
                <EmptyDescription>
                  {day === today
                    ? 'Fills show here as orders fill: paper ones in the paper ledger, live ones as the broker reports its executions; the market opens at 09:15. Earlier days are in the day picker.'
                    : 'Nothing filled on this day. Other days are in the day picker.'}
                </EmptyDescription>
              </EmptyHeader>
            </Empty>
          ) : (
            <>
              <TableScroll>
                <Table aria-label="Trades">
                  <TableHeader className={STICKY_HEAD}>
                    <TableRow className="hover:bg-transparent">
                      <SortHead by="time" sorting={sorting} onSort={onSort} className="pl-4">
                        Filled IST
                      </SortHead>
                      <SortHead by="run" sorting={sorting} onSort={onSort}>
                        Run · decision
                      </SortHead>
                      <TableHead>Contract</TableHead>
                      <TableHead>Side</TableHead>
                      <TableHead className="text-right">Lots</TableHead>
                      <SortHead by="price" sorting={sorting} onSort={onSort} align="right">
                        Price
                      </SortHead>
                      <TableHead>Quote used · trade number</TableHead>
                      <TableHead>Order</TableHead>
                      <TableHead className="pr-4 text-right">After sending</TableHead>
                    </TableRow>
                  </TableHeader>
                  <TableBody>
                    {page.rows.map((row) => (
                      <FillLine key={row.fill_id} row={row} onOpenRun={onOpenRun} onDecision={onDecision} />
                    ))}
                  </TableBody>
                </Table>
              </TableScroll>
              <Pager page={page.page} pageRows={page.page_rows} total={page.total} onPage={onPage} />
            </>
          )}
        </Card>
      )}
    </div>
  )
}

const PREFS = { runId: null as string | null, mode: 'all' as ModeFilter, sort: NEWEST_FIRST.sort, ascending: NEWEST_FIRST.ascending }
const VALID = { runId: isRunId, mode: isModeFilter, sort: isSortBy, ascending: isBoolean }

export function TradesPage() {
  const today = useToday()
  const [account] = usePickedAccount()
  const accountId = account?.account_id ?? null
  const runs = useRuns((p) => p.runs).data ?? []
  const [prefs, setPrefs] = useScreenPrefs('trades', PREFS, VALID)
  const [day, setDay] = useState<string | null>(null)
  const [decisionId, setDecisionId] = useState<number | null>(null)
  const [page, setPage] = useState(0)
  const health = useHealth()
  const runId = prefs.runId && runs.some((r) => r.run_id === prefs.runId && r.account_id === accountId) ? prefs.runId : null
  const shownDay = day ?? today
  const query: DayQuery | null =
    accountId === null
      ? null
      : { accountId, day: shownDay, ...(runId ? { runId } : {}), ...(decisionId !== null ? { decisionId } : {}), ...modeQuery(prefs.mode), page, sort: prefs.sort, ascending: prefs.ascending }
  const q = useTrades(query)
  if (accountId === null) return <NoAccount title="Trades" onAccounts={() => workspace.open('/accounts')} />
  return (
    <TradesScreen
      page={q.data}
      error={q.error}
      accountName={account?.name ?? 'the client account'}
      days={dayOptions(firstDay(runs, accountId), today)}
      day={shownDay}
      today={today}
      runId={runId}
      decisionId={decisionId}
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
      onDecision={(next) => {
        setDecisionId(next)
        setPage(0)
      }}
      onMode={(next) => {
        setPrefs({ mode: next })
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
