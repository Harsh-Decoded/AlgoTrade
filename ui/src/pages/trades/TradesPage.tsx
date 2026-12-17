// Trades (brief ALG-8b D1-D4, A1-A6; approved preview docs/design/screens/orders-and-trades): every fill on the header's
// client account's paper ledger on one IST trading day, newest first, 100 a page, each matched to the order it filled
// with the quote it used and how long after sending it filled. A settlement at expiry is a fill with no order (rule D2).
// On paper, fills come from the paper ledger (decision 0031). A decision number shows only that decision's fills.
import { ArrowLeftRightIcon, XIcon } from 'lucide-react'
import { useState } from 'react'
import { Button } from '@/components/ui/button'
import { Card, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'
import { Empty, EmptyDescription, EmptyHeader, EmptyMedia, EmptyTitle } from '@/components/ui/empty'
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from '@/components/ui/table'
import { ModeBadge } from '@/components/app/badges'
import { PaperOnlyNote, livePresent } from '@/components/app/paperOnly'
import { WholeChainButton, chainHref } from '@/components/app/chainLink'
import { PageHeader } from '@/components/app/data'
import {
  Count,
  DatabaseDown,
  DayPicker,
  DecisionLink,
  LoadingCard,
  NEWEST_FIRST,
  NoAccount,
  Pager,
  RECORD_ROW,
  RunFilter,
  RunLink,
  STICKY_HEAD,
  SortHead,
  SummaryLine,
  TableScroll,
  TwoLine,
  dayOptions,
  dayWords,
  firstDay,
  isBoolean,
  isRunId,
  isSortBy,
  useScreenPrefs,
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

function FillLine({ row, onOpenRun, onDecision }: { row: TradeFillRow; onOpenRun: (runId: string) => void; onDecision: (id: number) => void }) {
  const side = fillSideWords(row.side)
  const quote = quoteWords(row)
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
          <RunLink label={row.run_label} onOpen={() => onOpenRun(row.run_id)} />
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
        {row.order_id === null || row.sent_at === null ? (
          <TwoLine sub="settlement at expiry">
            <span className="text-muted-foreground">no order</span>
          </TwoLine>
        ) : (
          <TwoLine sub={`child ${row.child ?? 1} of ${row.children ?? 1}${row.attempt !== null && row.attempt > 1 ? ' · 2nd try' : ''}`}>sent {fmtClockMs(row.sent_at)}</TwoLine>
        )}
      </TableCell>
      <TableCell className="pr-4 text-right font-mono">{row.after_sending_ms === null ? '—' : elapsedWords(row.after_sending_ms)}</TableCell>
    </TableRow>
  )
}

function summaryItems(page: TradesPageData, decisionId: number | null) {
  const s = page.summary
  const orders = s.matched + s.orders_without_fill
  const items = []
  if (decisionId !== null) items.push(<>Showing {decisionRef(decisionId)} only</>)
  items.push(
    s.settlements === 0 ? (
      <>
        <Count n={s.fills} /> {s.fills === 1 ? 'fill' : 'fills'}
        {s.fills > 0 && (s.fills === 1 ? ', matched to its order' : ', each matched to its order')}
      </>
    ) : (
      <>
        <Count n={s.fills} /> fills: <Count n={s.matched} /> matched to their order, <Count n={s.settlements} /> {s.settlements === 1 ? 'settlement' : 'settlements'} at expiry
      </>
    ),
    <>
      <Count n={s.matched} /> of {fmtInt(orders)} {orders === 1 ? 'order' : 'orders'} filled
    </>,
    <>
      <Count n={s.orders_without_fill} tone="warn" /> {s.orders_without_fill === 1 ? 'order' : 'orders'} without a fill
    </>,
    <>
      <Count n={s.settlements} /> {s.settlements === 1 ? 'fill' : 'fills'} without an order (settlements at expiry)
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
  sorting: Sorting
  dbDown: boolean
  dbSince: string | null
  onDay: (day: string) => void
  onRun: (runId: string | null) => void
  onDecision: (decisionId: number | null) => void
  onPage: (page: number) => void
  onSort: (sorting: Sorting) => void
  onOpenRun: (runId: string) => void
  /** the picked decision's whole chain on Logs and alerts (brief ALG-8c C4) */
  onChain: (decisionId: number) => void
  onRetry: () => void
  /** live trading is on or a run is live: the page says it shows paper only until part 9b (brief ALG-9 G4) */
  paperOnly?: boolean
  onInteractive?: () => void
}

/** The page without its data sources, so every state can be drawn from plain values (tests). */
export function TradesScreen(props: TradesScreenProps) {
  const { page, error, accountName, days, day, today, runId, decisionId, sorting, dbDown, dbSince, onDay, onRun, onDecision, onPage, onSort, onOpenRun, onChain, onRetry, paperOnly, onInteractive } = props
  return (
    <div className="mx-auto flex w-full max-w-[1440px] flex-col gap-4 p-4">
      {dbDown && page && <DatabaseDown since={dbSince} body="The last rows stay, dimmed." />}
      <PageHeader title="Trades" description={`Every fill on ${accountName}’s paper ledger, matched to its order. Times IST.`} actions={<ModeBadge mode="paper" />} />
      {paperOnly && <PaperOnlyNote onInteractive={onInteractive} />}
      {!page && !error && <LoadingCard rows={8} />}
      {!page && error !== null && error !== undefined && <ErrorState error={error} what="Could not read the trades" onRetry={onRetry} className="w-auto" />}
      {page && (
        <Card className={cn('gap-3 pb-0', dbDown && 'opacity-60')}>
          <CardHeader>
            <CardTitle>{decisionId !== null ? `Trades of ${decisionRef(decisionId)}` : 'Trades'}</CardTitle>
            <CardDescription>One row per fill, newest first, each with the order it filled and the quote it used. On paper, fills come from the paper ledger at the best ask (a buy) or best bid (a sell).</CardDescription>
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
          {page.rows.length === 0 ? (
            <Empty className="border-t py-6">
              <EmptyHeader>
                <EmptyMedia variant="icon">
                  <ArrowLeftRightIcon />
                </EmptyMedia>
                <EmptyTitle>{runId ? `No fills ${day === today ? 'today' : `on ${dayWords(day, today)}`} for this run` : day === today ? 'No fills today yet' : `No fills on ${dayWords(day, today)}`}</EmptyTitle>
                <EmptyDescription>{day === today ? 'Fills show here as paper orders fill; the market opens at 09:15. Earlier days are in the day picker.' : 'Nothing filled on this day. Other days are in the day picker.'}</EmptyDescription>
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
                      <TableHead>Quote used</TableHead>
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
      {page && <p className="text-muted-foreground">On paper an order fills once and whole; a live order can fill in parts, and its fills will be listed under it.</p>}
    </div>
  )
}

const PREFS = { runId: null as string | null, sort: NEWEST_FIRST.sort, ascending: NEWEST_FIRST.ascending }
const VALID = { runId: isRunId, sort: isSortBy, ascending: isBoolean }

export function TradesPage() {
  const today = useToday()
  const [account] = usePickedAccount()
  const accountId = account?.account_id ?? null
  const runs = useRuns((p) => p.runs).data ?? []
  const paperOnly = useRuns(livePresent).data ?? false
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
      : { accountId, day: shownDay, ...(runId ? { runId } : {}), ...(decisionId !== null ? { decisionId } : {}), page, sort: prefs.sort, ascending: prefs.ascending }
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
      onPage={setPage}
      onSort={(next) => {
        setPrefs({ sort: next.sort, ascending: next.ascending })
        setPage(0)
      }}
      onOpenRun={(runId) => workspace.openLink(`/running?run=${runId}`)}
      onChain={(decisionId) => workspace.openLink(chainHref(decisionId))}
      onRetry={() => void q.refetch()}
      paperOnly={paperOnly}
      onInteractive={() => workspace.open('/interactive')}
    />
  )
}
