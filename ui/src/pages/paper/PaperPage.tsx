// Paper trading (brief ALG-8 E7-E9; approved preview, Paper trading chips): the paper ledger of the header's client
// account (paper money, booked and open P&L, balance, margin blocked, available), its paper runs and their simulated
// fills, newest first. Set paper money and Start a new paper period open the app-wide dialogs. Nothing here goes to the
// broker: paper orders fill in the paper ledger at the best bid or ask (Q-16).
import { ArrowLeftRightIcon, CirclePlusIcon, DatabaseIcon, RotateCcwIcon, UsersIcon, WalletIcon } from 'lucide-react'
import type { ReactNode } from 'react'
import { AlertDescription, AlertTitle } from '@/components/ui/alert'
import { Button } from '@/components/ui/button'
import { Card, CardAction, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'
import { Empty, EmptyContent, EmptyDescription, EmptyHeader, EmptyMedia, EmptyTitle } from '@/components/ui/empty'
import { Skeleton } from '@/components/ui/skeleton'
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from '@/components/ui/table'
import { ModeBadge } from '@/components/app/badges'
import { PageHeader } from '@/components/app/data'
import { Lamp } from '@/components/app/lights'
import { OrderSide, Pl } from '@/components/app/runParts'
import { eventTime, lightTone, positionWords, rupees, sumAmounts } from '@/components/app/runWords'
import { ErrorState } from '@/components/app/states'
import { DangerAlert } from '@/components/app/surfaces'
import { useToday } from '@/hooks/use-today'
import { brand } from '@/lib/brand'
import { usePickedAccount } from '@/lib/engine/accounts'
import { useHealth } from '@/lib/engine/health'
import { usePaperFills, useRuns } from '@/lib/engine/runs'
import type { FillRow, FillsPage, LedgerCard, RunCard, RunsPublished } from '@/lib/engine/types'
import { decisionRef } from '@/lib/engine/words'
import { fmtDayTime, fmtInt, fmtPrice, fmtTime } from '@/lib/format'
import { runsDialog } from '@/lib/runsDialog'
import { cn } from '@/lib/utils'
import { workspace } from '@/workspace/controller'

const NUMBER = 'text-right font-mono tabular-nums'

const isZero = (amount: string) => /^[0.]+$/.test(amount)

/** "2 open positions": the runs on the account holding legs. */
function openPositionsWords(runs: RunCard[]): string {
  const n = runs.filter((r) => r.positions.some((p) => p.kind === 'call_leg' || p.kind === 'put_leg')).length
  return n === 0 ? 'nothing open' : n === 1 ? '1 open position' : `${n} open positions`
}

function Tile({ name, children, sub }: { name: string; children: ReactNode; sub?: string }) {
  return (
    <div className="flex min-w-0 flex-col gap-0.5">
      <span className="text-muted-foreground">{name}</span>
      <span className="text-lg leading-snug font-medium">{children}</span>
      {sub && <span className="text-xs text-muted-foreground">{sub}</span>}
    </div>
  )
}

const Money = ({ value }: { value: string | null }) => (value === null ? <span className="text-muted-foreground">unknown</span> : <span className="font-mono tabular-nums">{rupees(value)}</span>)

/** What is blocked: the known margin, and in words what went ahead without a figure, which blocks nothing (rule Y3). */
function Blocked({ amount, notKnown }: { amount: string; notKnown: boolean }) {
  const known = isZero(amount) ? '' : rupees(amount)
  if (!notKnown) return known
  return (
    <>
      {known && `${known} + `}
      <span className="font-sans text-warning">{known ? 'not known' : 'Not known'}</span>
    </>
  )
}

function LedgerTiles({ ledger, runs }: { ledger: LedgerCard; runs: RunCard[] }) {
  const period = ledger.period!
  // rule Y3: opened without a margin figure, so nothing is taken off for it
  const notKnown = runs.filter((r) => r.margin_not_known).length
  const noneKnown = notKnown > 0 && isZero(ledger.blocked)
  return (
    <CardContent className="flex flex-col gap-3">
      <div className="grid grid-cols-2 gap-x-3 gap-y-3 md:grid-cols-3 xl:grid-cols-6">
        <Tile name="Paper money" sub={`set ${fmtDayTime(period.started_at)}`}>
          <Money value={period.money} />
        </Tile>
        <Tile name="Booked P&L">
          <Pl value={ledger.booked} />
        </Tile>
        <Tile name="Open P&L">
          <Pl value={ledger.open} />
        </Tile>
        <Tile name="Balance" sub="money + booked + open">
          <Money value={ledger.balance} />
        </Tile>
        <Tile name="Margin blocked" sub={`${openPositionsWords(runs)}${notKnown > 0 && !noneKnown ? `, ${fmtInt(notKnown)} not known` : ''}`}>
          {noneKnown ? <Blocked amount={ledger.blocked} notKnown /> : <Money value={ledger.blocked} />}
        </Tile>
        <Tile name="Available" sub={notKnown === 0 ? 'balance − blocked' : noneKnown ? 'no margin taken off' : 'balance − the known margin'}>
          <Money value={ledger.available} />
        </Tile>
      </div>
      <p className="text-muted-foreground">Margin blocked is the broker’s margin calculator figure when each position was opened; it does not follow the market while held.</p>
    </CardContent>
  )
}

function LedgerSection({ ledger, runs, onSetMoney, onNewPeriod }: { ledger: LedgerCard; runs: RunCard[]; onSetMoney: () => void; onNewPeriod: () => void }) {
  return (
    <Card className="gap-3">
      <CardHeader>
        <CardTitle>Paper ledger · {ledger.account_name}</CardTitle>
        <CardDescription>Paper money and every paper run’s P&amp;L on this account, before charges. Nothing here goes to the broker.</CardDescription>
        {ledger.period && (
          <CardAction>
            <Button variant="outline" onClick={onNewPeriod}>
              <RotateCcwIcon data-icon="inline-start" />
              Start a new paper period…
            </Button>
          </CardAction>
        )}
      </CardHeader>
      {ledger.period ? (
        <LedgerTiles ledger={ledger} runs={runs} />
      ) : (
        <Empty className="py-6">
          <EmptyHeader>
            <EmptyMedia variant="icon">
              <WalletIcon />
            </EmptyMedia>
            <EmptyTitle>No paper money yet for {ledger.account_name}</EmptyTitle>
            <EmptyDescription>Every paper run on the account uses it for margin and P&amp;L. Runs cannot start without it.</EmptyDescription>
          </EmptyHeader>
          <EmptyContent>
            <Button onClick={onSetMoney}>
              <WalletIcon data-icon="inline-start" />
              Set paper money
            </Button>
          </EmptyContent>
        </Empty>
      )}
    </Card>
  )
}

function RunsSection({ ledger, runs }: { ledger: LedgerCard; runs: RunCard[] }) {
  const blocked = sumAmounts(runs.map((r) => r.margin_blocked)) ?? '0'
  const notKnown = runs.some((r) => r.margin_not_known)
  const total = sumAmounts(runs.map((r) => (r.money.unknown ? null : r.money.since_start)))
  return (
    <Card className="gap-3">
      <CardHeader>
        <CardTitle>Paper runs on {ledger.account_name}</CardTitle>
      </CardHeader>
      {runs.length === 0 ? (
        <CardContent className="text-muted-foreground">No paper runs yet.</CardContent>
      ) : (
        <Table>
          <TableHeader>
            <TableRow>
              <TableHead className="pl-4">Run</TableHead>
              <TableHead>State</TableHead>
              <TableHead>Holds</TableHead>
              <TableHead className="text-right">Margin blocked</TableHead>
              <TableHead className="pr-4 text-right">P&amp;L since start</TableHead>
            </TableRow>
          </TableHeader>
          <TableBody className="[&_td:first-child]:pl-4 [&_td:last-child]:pr-4">
            {runs.map((r) => (
              <TableRow key={r.run_id} className={cn(r.status === 'stopped' && 'text-muted-foreground')}>
                <TableCell>{r.label}</TableCell>
                <TableCell>
                  <Lamp tone={lightTone(r.light.tone)} word={r.light.short} title={r.light.words} />
                </TableCell>
                <TableCell className="font-mono">{positionWords(r)}</TableCell>
                <TableCell className={NUMBER}>
                  <Blocked amount={r.margin_blocked} notKnown={r.margin_not_known} />
                </TableCell>
                <TableCell className="text-right">
                  <Pl value={r.money.unknown ? null : r.money.since_start} />
                </TableCell>
              </TableRow>
            ))}
            <TableRow className="font-medium">
              <TableCell colSpan={3}>Total</TableCell>
              <TableCell className={NUMBER}>{notKnown ? <Blocked amount={blocked} notKnown /> : rupees(blocked)}</TableCell>
              <TableCell className="text-right">
                <Pl value={total} />
              </TableCell>
            </TableRow>
          </TableBody>
        </Table>
      )}
    </Card>
  )
}

const FROM: Record<string, string> = { ask: 'best ask', bid: 'best bid', expiry: 'expiry' }

function FillLine({ fill, today }: { fill: FillRow; today: string }) {
  const lots = fill.lots === null ? `${fmtInt(fill.units)} units` : fill.order_lots.length > 1 ? `${fill.lots} (${fill.order_lots.join(', ')})` : String(fill.lots)
  return (
    <TableRow>
      <TableCell className="font-mono">{eventTime(fill.at, today)}</TableCell>
      <TableCell>{fill.run_label}</TableCell>
      <TableCell className="font-mono">{fill.contract}</TableCell>
      <TableCell>
        <OrderSide side={fill.side} />
      </TableCell>
      <TableCell className={NUMBER}>{lots}</TableCell>
      <TableCell className={NUMBER}>{fmtPrice(fill.price)}</TableCell>
      <TableCell className="text-muted-foreground">{FROM[fill.from] ?? fill.from}</TableCell>
      <TableCell className="font-mono text-muted-foreground">{decisionRef(fill.decision_id)}</TableCell>
    </TableRow>
  )
}

function FillsSection({ fills, error, onRetry, today, onTrades }: { fills: FillsPage | undefined; error: unknown; onRetry: () => void; today: string; onTrades: () => void }) {
  return (
    <Card className="gap-3">
      <CardHeader>
        <CardTitle>Simulated fills</CardTitle>
        <CardDescription>Each paper order fills at once and in full at the best ask (buy) or best bid (sell) of a quote from the last 60 seconds. Newest first.</CardDescription>
        <CardAction>
          <Button variant="ghost" onClick={onTrades}>
            <ArrowLeftRightIcon data-icon="inline-start" />
            All fills: Trades
          </Button>
        </CardAction>
      </CardHeader>
      {error && !fills ? (
        <CardContent>
          <ErrorState error={error} onRetry={onRetry} what="Could not read the simulated fills" />
        </CardContent>
      ) : !fills ? (
        <CardContent className="flex flex-col gap-2" aria-busy="true" aria-label="Loading">
          {[85, 70, 78].map((w) => (
            <Skeleton key={w} className="h-3" style={{ width: `${w}%` }} />
          ))}
        </CardContent>
      ) : fills.rows.length === 0 ? (
        <CardContent className="text-muted-foreground">No fills yet.</CardContent>
      ) : (
        <>
          <Table aria-label="Simulated fills">
            <TableHeader>
              <TableRow>
                <TableHead className="pl-4">Time IST</TableHead>
                <TableHead>Run</TableHead>
                <TableHead>Contract</TableHead>
                <TableHead>Side</TableHead>
                <TableHead className="text-right">Lots (orders)</TableHead>
                <TableHead className="text-right">Price</TableHead>
                <TableHead>From</TableHead>
                <TableHead className="pr-4">Decision</TableHead>
              </TableRow>
            </TableHeader>
            <TableBody className="[&_td:first-child]:pl-4 [&_td:last-child]:pr-4">
              {fills.rows.map((f, i) => (
                <FillLine key={`${f.at}:${i}`} fill={f} today={today} />
              ))}
            </TableBody>
          </Table>
          {fills.more && <CardContent className="text-muted-foreground">The newest {fmtInt(fills.rows.length)} fills of this paper period.</CardContent>}
        </>
      )}
    </Card>
  )
}

function PaperSkeleton() {
  return (
    <Card className="gap-3" aria-busy="true" aria-label="Loading">
      <CardHeader>
        <Skeleton className="h-4 w-40" />
      </CardHeader>
      <CardContent className="grid grid-cols-2 gap-3 md:grid-cols-3 xl:grid-cols-6">
        {[1, 2, 3, 4, 5, 6].map((i) => (
          <div key={i} className="flex flex-col gap-1.5">
            <Skeleton className="h-3 w-3/4" />
            <Skeleton className="h-4 w-11/12" />
          </div>
        ))}
      </CardContent>
    </Card>
  )
}

export type PaperScreenProps = {
  published?: RunsPublished
  error: unknown
  /** the header's client account; null when there is none */
  accountId: string | null
  fills?: FillsPage
  fillsError: unknown
  dbDown: boolean
  today: string
  onRetry: () => void
  onRetryFills: () => void
  onSetMoney: (accountId: string) => void
  onNewPeriod: (accountId: string) => void
  onAccounts: () => void
  /** Trades lists every fill, matched to its order (brief ALG-8b) */
  onTrades: () => void
}

/** The page without its data sources, so every state can be drawn from plain values (tests). */
export function PaperScreen({ published, error, accountId, fills, fillsError, dbDown, today, onRetry, onRetryFills, onSetMoney, onNewPeriod, onAccounts, onTrades }: PaperScreenProps) {
  const ledger = published?.ledgers.find((l) => l.account_id === accountId) ?? null
  // the paper ledger counts the account's paper runs only (brief ALG-9 B7)
  const runs = published?.runs.filter((r) => r.account_id === accountId && r.mode === 'paper') ?? []
  return (
    <div className="mx-auto flex w-full max-w-[1280px] flex-col gap-4 p-4">
      {dbDown && published && (
        <DangerAlert role="alert">
          <DatabaseIcon />
          <AlertTitle>The database is not reachable{published.at ? `: not updating since ${fmtTime(published.at)}` : ''}</AlertTitle>
          <AlertDescription>No order is sent while it is down. {brand.product} tries again every 5 seconds.</AlertDescription>
        </DangerAlert>
      )}
      <PageHeader title="Paper trading" description="Virtual money and simulated fills on live prices, per client account. Times IST." actions={<ModeBadge mode="paper" />} />
      {!published && !error && <PaperSkeleton />}
      {!published && <ErrorState error={error} what="Could not read the paper ledger" onRetry={onRetry} className="w-auto" />}
      {published && !ledger && (
        <Card>
          <Empty className="py-6">
            <EmptyHeader>
              <EmptyMedia variant="icon">
                <UsersIcon />
              </EmptyMedia>
              <EmptyTitle>No client account yet</EmptyTitle>
              <EmptyDescription>Each client account has its own paper ledger. Add the account on Client accounts first.</EmptyDescription>
            </EmptyHeader>
            <EmptyContent>
              <Button onClick={onAccounts}>
                <CirclePlusIcon data-icon="inline-start" />
                Client accounts
              </Button>
            </EmptyContent>
          </Empty>
        </Card>
      )}
      {published && ledger && (
        <div className={cn('flex flex-col gap-4', dbDown && 'opacity-60')}>
          <LedgerSection ledger={ledger} runs={runs} onSetMoney={() => onSetMoney(ledger.account_id)} onNewPeriod={() => onNewPeriod(ledger.account_id)} />
          <RunsSection ledger={ledger} runs={runs} />
          {ledger.period && <FillsSection fills={fills} error={fillsError} onRetry={onRetryFills} today={today} onTrades={onTrades} />}
        </div>
      )}
    </div>
  )
}

export function PaperPage() {
  const q = useRuns()
  const [account] = usePickedAccount()
  const accountId = account?.account_id ?? null
  const fills = usePaperFills(accountId)
  const health = useHealth()
  const today = useToday()
  return (
    <PaperScreen
      published={q.data}
      error={q.error}
      accountId={accountId}
      fills={fills.data}
      fillsError={fills.error}
      dbDown={health?.database.state === 'down'}
      today={today}
      onRetry={() => void q.refetch()}
      onRetryFills={() => void fills.refetch()}
      onSetMoney={runsDialog.paperMoney}
      onNewPeriod={runsDialog.newPeriod}
      onAccounts={() => workspace.open('/accounts')}
      onTrades={() => workspace.open('/trades')}
    />
  )
}
