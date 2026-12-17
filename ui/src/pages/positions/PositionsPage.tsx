// Positions (brief ALG-8b B1-B6; approved preview docs/design/screens/positions): the open legs and hedges of the paper
// runs on the header's client account, from the paper ledger, grouped by run in the order of Running strategies, with
// each run's P&L and the account's open P&L (the same figure as Paper trading's). It moves with every price tick: the
// runs' cards bring it (lib/engine/runs.ts). Read-only (rule A2): Check positions, Pause and Stop & square off stay on
// Running strategies. A position is never shown as held while its orders are out (addendum F.7); a P&L without a price
// says "unknown", never a guess (rule B2).
import { ActivityIcon, CalendarClockIcon, CircleAlertIcon, CirclePlusIcon, CircleXIcon, HourglassIcon, LayersIcon, ListChecksIcon, UsersIcon, WifiOffIcon } from 'lucide-react'
import { Fragment, type ReactNode } from 'react'
import { AlertAction, AlertDescription, AlertTitle } from '@/components/ui/alert'
import { Button } from '@/components/ui/button'
import { Card, CardAction, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'
import { Empty, EmptyContent, EmptyDescription, EmptyHeader, EmptyMedia, EmptyTitle } from '@/components/ui/empty'
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from '@/components/ui/table'
import { ModeBadge } from '@/components/app/badges'
import { PaperOnlyNote, livePresent } from '@/components/app/paperOnly'
import { PageHeader } from '@/components/app/data'
import { Lamp, type LightTone } from '@/components/app/lights'
import { DatabaseDown, LoadingCard, NUMBER, RunLink } from '@/components/app/records'
import { groupState, groupSub, lastMatchWords, legName, noHedgeLine, openLinesSub, orderSideWord, positionNotes, pricesWords, type PositionNote } from '@/components/app/recordWords'
import { Pl } from '@/components/app/runParts'
import { ErrorState } from '@/components/app/states'
import { DangerAlert } from '@/components/app/surfaces'
import { useToday } from '@/hooks/use-today'
import { brand } from '@/lib/brand'
import { usePickedAccount } from '@/lib/engine/accounts'
import { useHealth } from '@/lib/engine/health'
import { useMarketData, useTickers } from '@/lib/engine/marketData'
import { useOrders } from '@/lib/engine/records'
import { useRuns } from '@/lib/engine/runs'
import type { PaperOrderRow, PositionLine, RunCard, RunsPublished } from '@/lib/engine/types'
import { newestUpdate } from '@/components/app/marketWords'
import { fmtInt, fmtPrice, fmtTime } from '@/lib/format'
import { cn } from '@/lib/utils'
import { workspace } from '@/workspace/controller'

export type PricesTile = { tone: LightTone; word: string; sub: string; downSince: string | null }

function Tile({ name, children, sub }: { name: string; children: ReactNode; sub?: string }) {
  return (
    <div className="flex min-w-0 flex-col gap-0.5 border-border xl:not-first:border-l xl:not-first:pl-3.5">
      <span className="text-muted-foreground">{name}</span>
      <span className="text-lg leading-snug font-medium">{children}</span>
      {sub && <span className="text-[11px] text-muted-foreground">{sub}</span>}
    </div>
  )
}

/** A line's LTP (rules B2, B6): live; "Close" outside market hours; as last seen with its time while there is none. */
function Ltp({ line, marketOpen, waitingFor }: { line: PositionLine; marketOpen: boolean; waitingFor: string | null }) {
  if (waitingFor) return <span className="text-muted-foreground">{waitingFor}</span>
  if (line.last_price !== null) {
    return marketOpen ? (
      <>{fmtPrice(line.last_price)}</>
    ) : (
      <span title="Market closed: the last close">
        {fmtPrice(line.last_price)} <span className="font-sans text-muted-foreground">Close</span>
      </span>
    )
  }
  if (line.seen_price === null) return <span className="text-muted-foreground">—</span>
  return <span className="text-muted-foreground" title="Last seen: Market Data has no live price now">{`${fmtPrice(line.seen_price)} · ${line.seen_at ? fmtTime(line.seen_at) : 'last seen'}`}</span>
}

function SideWord({ line }: { line: PositionLine }) {
  if (line.missing) return null
  if (line.waiting) {
    const word = orderSideWord(line.side === 'bought' ? 'buy' : 'sell')
    return <span className={line.side === 'bought' ? 'text-success' : 'text-destructive'}>{word}</span>
  }
  return <span className={line.side === 'bought' ? 'text-success' : 'text-destructive'}>{line.side === 'bought' ? 'Bought' : 'Sold'}</span>
}

function LineRow({ card, line, marketOpen, orders }: { card: RunCard; line: PositionLine; marketOpen: boolean; orders: PaperOrderRow[] }) {
  const bad = line.missing || (line.kind === 'other' && card.state === 'needs_attention')
  const sent = line.waiting && orders.some((o) => o.run_id === card.run_id && o.status === 'open' && o.contract === line.contract)
  const waitingFor = sent ? (line.side === 'bought' ? 'no ask yet' : 'no bid yet') : null
  return (
    <TableRow className={cn(line.waiting && 'text-muted-foreground', bad && 'text-destructive')} data-state={bad ? 'mismatch' : line.waiting ? 'waiting' : undefined}>
      <TableCell className="pl-4">{legName(card, line)}</TableCell>
      <TableCell className="font-mono">{line.contract}</TableCell>
      <TableCell>
        <SideWord line={line} />
      </TableCell>
      {line.missing ? (
        <TableCell colSpan={5} className="text-destructive">
          Not held: the run’s record has it, the paper ledger does not
        </TableCell>
      ) : (
        <>
          <TableCell className={NUMBER}>{line.lots === null ? '' : fmtInt(line.lots)}</TableCell>
          <TableCell className={NUMBER}>{fmtInt(line.units)}</TableCell>
          <TableCell className={NUMBER}>{line.average_price === null ? <span className="text-muted-foreground">waiting</span> : fmtPrice(line.average_price)}</TableCell>
          <TableCell className={NUMBER}>
            <Ltp line={line} marketOpen={marketOpen} waitingFor={waitingFor} />
          </TableCell>
          <TableCell className="pr-4 text-right">{line.waiting ? <span className="text-muted-foreground">no fill yet</span> : <Pl value={line.pnl} />}</TableCell>
        </>
      )}
    </TableRow>
  )
}

const NOTE_ICON = { roll: CalendarClockIcon, waiting: HourglassIcon, missing: CircleXIcon, other: CircleXIcon, hedge: null } as const

function NoteRow({ kind, text }: PositionNote) {
  const Icon = NOTE_ICON[kind]
  const bad = kind === 'missing' || kind === 'other'
  return (
    <TableRow className="hover:bg-transparent">
      <TableCell />
      <TableCell colSpan={7} className={cn('py-1 pr-4 text-[11px] whitespace-normal text-muted-foreground', bad && 'text-destructive')}>
        <span className="inline-flex items-start gap-1.5">
          {Icon && <Icon aria-hidden="true" className="mt-0.5 size-3 flex-none" />}
          <span>{text}</span>
        </span>
      </TableCell>
    </TableRow>
  )
}

/** One run: its head row with the state and subtotal, its lines in the order call, put, hedge, and their notes. */
function RunGroup({ card, today, marketOpen, orders, onOpenRun }: { card: RunCard; today: string; marketOpen: boolean; orders: PaperOrderRow[]; onOpenRun: (runId: string) => void }) {
  const state = groupState(card, today)
  const notes = positionNotes(card, today, orders)
  const holdsLegs = card.positions.some((p) => (p.kind === 'call_leg' || p.kind === 'put_leg') && !p.missing)
  const hasHedge = card.positions.some((p) => p.kind === 'hedge')
  const noteAfter = (after: PositionNote['after']) => notes.filter((n) => n.after === after).map((n, i) => <NoteRow key={`${after}:${i}`} {...n} />)
  const lastHedge = card.positions.findLastIndex((p) => p.kind === 'hedge')
  const subtotal = card.positions.length === 0 ? null : card.money.unknown ? <Pl value={null} /> : <Pl value={card.positions_open} />
  return (
    <>
      <TableRow className="bg-foreground/[0.04] hover:bg-foreground/[0.04]" data-run={card.run_id}>
        <TableCell colSpan={7} className="py-1.5 pl-4">
          <span className="flex flex-wrap items-center gap-2">
            <RunLink label={card.label} onOpen={() => onOpenRun(card.run_id)} className="font-semibold" />
            <ModeBadge mode={card.mode} size="sm" />
            <Lamp tone={state.tone} word={state.word} title={card.light.words} />
            <span className="text-muted-foreground">{groupSub(card)}</span>
          </span>
        </TableCell>
        <TableCell className="pr-4 text-right">{subtotal}</TableCell>
      </TableRow>
      {card.positions.map((line, i) => (
        <Fragment key={`${line.kind}:${line.instrument_id}:${line.waiting}:${line.missing}`}>
          <LineRow card={card} line={line} marketOpen={marketOpen} orders={orders} />
          {line.waiting && noteAfter(line.instrument_id)}
          {i === lastHedge && noteAfter('hedge')}
        </Fragment>
      ))}
      {holdsLegs && !hasHedge && (
        <TableRow className="hover:bg-transparent">
          <TableCell className="pl-4">Hedge</TableCell>
          <TableCell colSpan={7} className="text-muted-foreground">
            {noHedgeLine(card)}
          </TableCell>
        </TableRow>
      )}
      {noteAfter('group')}
    </>
  )
}

function Summary({ runs, open, unknown, published, prices }: { runs: RunCard[]; open: string | null; unknown: boolean; published: RunsPublished; prices: PricesTile }) {
  const lines = runs.reduce((n, r) => n + r.positions.length, 0)
  const holding = runs.filter((r) => r.positions.some((p) => !p.waiting && !p.missing)).length
  const waiting = runs.filter((r) => r.positions.some((p) => p.waiting)).length
  const nothing = runs.filter((r) => r.positions.length === 0).length
  const hedges = runs.some((r) => r.positions.some((p) => p.kind === 'hedge' && !p.waiting))
  const attention = runs.some((r) => r.state === 'needs_attention')
  const openSub = unknown ? 'LTP as last seen' : attention ? 'what the paper ledger holds' : waiting ? 'a leg waiting for its fill counts nothing yet' : lines === 0 ? 'nothing open' : hedges ? 'legs and hedges' : 'legs only; no hedge held now'
  const match = lastMatchWords(published.last_match, runs)
  return (
    <Card className="py-3.5">
      <CardContent className="grid grid-cols-2 gap-x-3.5 gap-y-3 xl:grid-cols-4">
        <Tile name="Open P&L" sub={openSub}>
          {lines === 0 ? <span className="font-mono tabular-nums">₹0.00</span> : <Pl value={unknown ? null : open} />}
        </Tile>
        <Tile name="Open lines" sub={openLinesSub(holding, waiting, nothing)}>
          <span className="font-mono tabular-nums">{fmtInt(lines)}</span>
        </Tile>
        <Tile name="Last match" sub={match.sub}>
          <Lamp tone={match.tone} word={match.word} title={`Each run’s record matched with the paper ledger: ${match.sub}`} />
        </Tile>
        <Tile name="Prices" sub={prices.sub}>
          <Lamp tone={prices.tone} word={prices.word} title={`Market Data: ${prices.sub || prices.word}`} />
        </Tile>
      </CardContent>
    </Card>
  )
}

export type PositionsScreenProps = {
  published?: RunsPublished
  error: unknown
  /** the header's client account; null when there is none */
  accountId: string | null
  /** today's open orders on the account, for the legs waiting for their fill (rule B3) */
  openOrders: PaperOrderRow[]
  prices: PricesTile
  dbDown: boolean
  today: string
  onRetry: () => void
  /** opens the run on Running strategies; `check` opens its Check positions too (rule B5) */
  onOpenRun: (runId: string, check?: boolean) => void
  onRunning: () => void
  onNewRun: () => void
  onAccounts: () => void
  onInteractive?: () => void
}

/** The page without its data sources, so every state can be drawn from plain values (tests). */
export function PositionsScreen({ published, error, accountId, openOrders, prices, dbDown, today, onRetry, onOpenRun, onRunning, onNewRun, onAccounts, onInteractive }: PositionsScreenProps) {
  const ledger = published?.ledgers.find((l) => l.account_id === accountId) ?? null
  const accountName = ledger?.account_name ?? 'the client account'
  // paper runs only until part 9b (brief ALG-9 G4): a live run's legs are on Running strategies and Interactive API
  const runs = published?.runs.filter((r) => r.account_id === accountId && r.status !== 'stopped' && r.mode === 'paper') ?? []
  const holders = runs.filter((r) => r.positions.length > 0)
  const unknown = holders.some((r) => r.money.unknown)
  const attention = runs.filter((r) => r.state === 'needs_attention')
  const marketOpen = published?.market_open ?? true
  const waitingNote = runs.some((r) => r.positions.some((p) => p.waiting))
  const totalSub = unknown ? 'unknown until prices are back' : waitingNote ? 'a leg waiting for its fill counts no P&L' : attention.length > 0 ? 'the paper ledger’s lines, held or not as the record says' : 'the same as Paper trading’s open P&L'
  return (
    <div className="mx-auto flex w-full max-w-[1280px] flex-col gap-4 p-4">
      {dbDown && published && <DatabaseDown since={published.at} body="The last figures stay, dimmed. No order is sent while it is down." />}
      <PageHeader title="Positions" description={`Open legs and hedges of the paper runs on ${accountName}, from the paper ledger. P&L before charges. Times IST.`} actions={<ModeBadge mode="paper" />} />
      {livePresent(published) && <PaperOnlyNote onInteractive={onInteractive} />}
      {published && unknown && (
        <DangerAlert>
          <WifiOffIcon />
          <AlertTitle>P&amp;L unknown{prices.downSince ? `: Market Data down since ${fmtTime(prices.downSince)}` : ': no live price'}</AlertTitle>
          <AlertDescription>LTP as last seen, with its time. Nothing new opens and max loss cannot act until prices are back. Market Data reconnects by itself.</AlertDescription>
        </DangerAlert>
      )}
      {attention.map((card) => (
        <DangerAlert key={card.run_id}>
          <CircleAlertIcon />
          <AlertTitle>{card.label} needs attention</AlertTitle>
          <AlertDescription>{`${card.attention?.words ?? 'Its record and the paper ledger differ'}. Nothing is sent for this run until you check its positions: take them as the run’s record, or square them off.`}</AlertDescription>
          <AlertAction>
            <Button size="sm" variant="outline" onClick={() => onOpenRun(card.run_id, true)}>
              <ListChecksIcon data-icon="inline-start" />
              Check positions…
            </Button>
          </AlertAction>
        </DangerAlert>
      ))}
      {!published && !error && (
        <>
          <LoadingCard rows={2} />
          <LoadingCard rows={6} />
        </>
      )}
      {!published && error !== null && error !== undefined && <ErrorState error={error} what="Could not read the positions" onRetry={onRetry} className="w-auto" />}
      {published && !ledger && (
        <Card>
          <Empty className="py-6">
            <EmptyHeader>
              <EmptyMedia variant="icon">
                <UsersIcon />
              </EmptyMedia>
              <EmptyTitle>No client account yet</EmptyTitle>
              <EmptyDescription>Positions are kept per client account. Add the account on Client accounts first.</EmptyDescription>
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
          <Summary runs={runs} open={ledger.open} unknown={unknown} published={published} prices={prices} />
          {holders.length === 0 ? (
            <Card>
              <CardHeader>
                <CardTitle>Open legs and hedges</CardTitle>
              </CardHeader>
              <Empty className="py-6">
                <EmptyHeader>
                  <EmptyMedia variant="icon">
                    <LayersIcon />
                  </EmptyMedia>
                  <EmptyTitle>Nothing is open on {ledger.account_name}’s paper ledger</EmptyTitle>
                  <EmptyDescription>
                    {runs.length === 0
                      ? 'No paper run is following on this account. A run’s legs and hedge show here from its first entry.'
                      : `${runs.length === 1 ? `${runs[0]?.label} holds` : `Its ${fmtInt(runs.length)} runs hold`} nothing now. A run’s legs and hedge show here from its next entry.`}
                  </EmptyDescription>
                </EmptyHeader>
                <EmptyContent>
                  {runs.length === 0 ? (
                    <Button onClick={onNewRun}>
                      <CirclePlusIcon data-icon="inline-start" />
                      New strategy run
                    </Button>
                  ) : (
                    <Button onClick={onRunning}>
                      <ActivityIcon data-icon="inline-start" />
                      Running strategies
                    </Button>
                  )}
                </EmptyContent>
              </Empty>
            </Card>
          ) : (
            <Card className="gap-3 pb-0">
              <CardHeader>
                <CardTitle>Open legs and hedges</CardTitle>
                <CardDescription>{unknown ? 'LTP as last seen: P&L unknown' : 'Grouped by run, in the order of Running strategies. Stopped runs hold nothing and are left out.'}</CardDescription>
                <CardAction>
                  <Button variant="ghost" size="sm" onClick={onRunning}>
                    <ActivityIcon data-icon="inline-start" />
                    Running strategies
                  </Button>
                </CardAction>
              </CardHeader>
              <Table aria-label="Open legs and hedges">
                <TableHeader>
                  <TableRow>
                    <TableHead className="pl-4">Leg</TableHead>
                    <TableHead>Contract</TableHead>
                    <TableHead>Side</TableHead>
                    <TableHead className="text-right">Lots</TableHead>
                    <TableHead className="text-right">Units</TableHead>
                    <TableHead className="text-right">Avg price</TableHead>
                    <TableHead className="text-right">LTP</TableHead>
                    <TableHead className="pr-4 text-right">P&amp;L</TableHead>
                  </TableRow>
                </TableHeader>
                <TableBody>
                  {runs.map((card) => (
                    <RunGroup key={card.run_id} card={card} today={today} marketOpen={marketOpen} orders={openOrders} onOpenRun={onOpenRun} />
                  ))}
                  <TableRow className="border-t font-medium hover:bg-transparent">
                    <TableCell colSpan={7} className="pl-4">
                      Open P&amp;L on {ledger.account_name} <span className="font-normal text-muted-foreground">· {totalSub}</span>
                    </TableCell>
                    <TableCell className="pr-4 text-right">
                      <Pl value={unknown ? null : ledger.open} />
                    </TableCell>
                  </TableRow>
                </TableBody>
              </Table>
            </Card>
          )}
          <p className="text-muted-foreground">The broker’s own positions for {ledger.account_name} (placed outside {brand.product}) are on Interactive API. With live trading, this screen also shows the broker’s view.</p>
        </div>
      )}
    </div>
  )
}

export function PositionsPage() {
  const q = useRuns()
  const [account] = usePickedAccount()
  const accountId = account?.account_id ?? null
  const waiting = (q.data?.runs ?? []).some((r) => r.account_id === accountId && r.positions.some((p) => p.waiting))
  const orders = useOrders(waiting && accountId !== null ? { accountId, status: 'open' } : null)
  const md = useMarketData().data ?? null
  const newest = useTickers((t) => newestUpdate(t.tickers)).data ?? null
  const health = useHealth()
  const today = useToday()
  return (
    <PositionsScreen
      published={q.data}
      error={q.error}
      accountId={accountId}
      openOrders={waiting ? (orders.data?.rows ?? []) : []}
      prices={pricesWords(md, newest)}
      dbDown={health?.database.state === 'down'}
      today={today}
      onRetry={() => void q.refetch()}
      onOpenRun={(runId, check) => workspace.openLink(`/running?run=${runId}${check ? '&check=1' : ''}`)}
      onRunning={() => workspace.open('/running')}
      onNewRun={() => workspace.open('/new-run')}
      onAccounts={() => workspace.open('/accounts')}
      onInteractive={() => workspace.open('/interactive')}
    />
  )
}
