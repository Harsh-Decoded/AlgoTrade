// Positions (brief ALG-8b B1-B6; part 9b A1-A6, B1-B6; approved previews docs/design/screens/positions): the open legs
// and hedges of the paper and live runs on the header's client account, grouped by run in the order of Running
// strategies, each run with its mode and its P&L. A paper run's lines come from the paper ledger; a live run's from its
// fills at the broker, beside what the broker held at the last minute match. Paper and live money are never added: a
// LIVE and a PAPER figure (9b A3). It moves with every price tick: the runs' cards bring it (lib/engine/runs.ts).
// Read-only (rule A2): Check positions, Pause and Stop & square off stay on Running strategies. A position is never shown
// as held while its orders are out (addendum F.7); a P&L without a price says "unknown", never a guess (rule B2).
import { ActivityIcon, ArrowRightIcon, CalendarClockIcon, CircleAlertIcon, CirclePlusIcon, CircleXIcon, HourglassIcon, LayersIcon, ListChecksIcon, TriangleAlertIcon, UsersIcon, WifiOffIcon } from 'lucide-react'
import { Fragment, type ReactNode } from 'react'
import { AlertAction, AlertDescription, AlertTitle } from '@/components/ui/alert'
import { Button } from '@/components/ui/button'
import { Card, CardAction, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'
import { Empty, EmptyContent, EmptyDescription, EmptyHeader, EmptyMedia, EmptyTitle } from '@/components/ui/empty'
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from '@/components/ui/table'
import { ModeBadge } from '@/components/app/badges'
import { PageHeader } from '@/components/app/data'
import { Lamp, type LightTone } from '@/components/app/lights'
import { nextMatchWords } from '@/components/app/matchWords'
import { DatabaseDown, LoadingCard, ModePicker, NUMBER, NoLiveRun, RunLink, TwoLine, hasLiveRun, isModeFilter, useScreenPrefs, type ModeFilter } from '@/components/app/records'
import {
  brokerCell,
  brokerFiguresOld,
  brokerMatchLamp,
  contractMatchOf,
  differsBanner,
  differsNote,
  groupState,
  groupSub,
  lastMatchWords,
  legName,
  noHedgeLine,
  openLinesSub,
  orderSideWord,
  positionNotes,
  pricesWords,
  type PositionNote,
} from '@/components/app/recordWords'
import { Pl } from '@/components/app/runParts'
import { signedUnits, sumAmounts } from '@/components/app/runWords'
import { ErrorState } from '@/components/app/states'
import { DangerAlert } from '@/components/app/surfaces'
import { useToday } from '@/hooks/use-today'
import { brand } from '@/lib/brand'
import { usePickedAccount } from '@/lib/engine/accounts'
import { useHealth } from '@/lib/engine/health'
import { useMarketData, useTickers } from '@/lib/engine/marketData'
import { useOrders } from '@/lib/engine/records'
import { useRuns } from '@/lib/engine/runs'
import type { BrokerMatchView, PositionLine, RunCard, RunOrderRow, RunsPublished, TradingMode } from '@/lib/engine/types'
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

/** One mode's figure or light in a tile (9b B2): its badge first, so the LIVE and PAPER lines are never read as one. */
function ModeLine({ mode, children }: { mode: TradingMode; children: ReactNode }) {
  return (
    <span className="flex items-center gap-1.5">
      <ModeBadge mode={mode} size="xs" />
      {children}
    </span>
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

/**
 * The broker's side of a live line (9b B1, B4); a paper line shows a dash: the paper ledger is matched to its record.
 * Figures from a match that is no longer the last minute's are dimmed, with why (9b edge cases).
 */
function AtBroker({ card, line, context }: { card: RunCard; line: PositionLine; context: Context }) {
  if (card.mode === 'paper' || line.missing) return <span className="text-muted-foreground">—</span>
  const cell = brokerCell(line, context.match, context.nextMatch)
  if (cell.kind === 'units' && context.old) {
    return (
      <span className="text-muted-foreground" title={context.old}>
        <TwoLine className="items-end" sub={cell.sub && <span className="font-sans">{cell.sub}</span>}>
          {cell.main}
        </TwoLine>
      </span>
    )
  }
  if (cell.kind === 'muted') {
    return (
      <span className="font-sans text-muted-foreground" title={cell.title ?? undefined}>
        {cell.main}
      </span>
    )
  }
  return (
    <span title={cell.title ?? undefined}>
      <TwoLine className="items-end" sub={cell.sub && <span className={cn('font-sans', cell.kind === 'differs' && 'text-destructive')}>{cell.sub}</span>}>
        {cell.main}
      </TwoLine>
    </span>
  )
}

type Context = {
  today: string
  marketOpen: boolean
  orders: RunOrderRow[]
  match: BrokerMatchView | undefined
  nextMatch: string
  /** why the broker's figures are old, or null (9b edge cases) */
  old: string | null
  withBroker: boolean
}

function LineRow({ card, line, context }: { card: RunCard; line: PositionLine; context: Context }) {
  const differs = card.mode === 'live' && contractMatchOf(context.match, line)?.state === 'differs'
  const bad = line.missing || differs || (line.kind === 'other' && card.state === 'needs_attention')
  // a paper order fills at the first price on its side; a live one is at the broker (9b B3)
  const sent = card.mode === 'paper' && line.waiting && context.orders.some((o) => o.run_id === card.run_id && o.status === 'open' && o.contract === line.contract)
  const waitingFor = sent ? (line.side === 'bought' ? 'no ask yet' : 'no bid yet') : null
  const span = context.withBroker ? 6 : 5
  return (
    <TableRow className={cn(line.waiting && 'text-muted-foreground', bad && 'text-destructive')} data-state={bad ? 'mismatch' : line.waiting ? 'waiting' : undefined}>
      <TableCell className="pl-4">{legName(card, line)}</TableCell>
      <TableCell className="font-mono">{line.contract}</TableCell>
      <TableCell>
        <SideWord line={line} />
      </TableCell>
      {line.missing ? (
        <TableCell colSpan={span} className="text-destructive">
          Not held: the run’s record has it, the paper ledger does not
        </TableCell>
      ) : (
        <>
          <TableCell className={NUMBER}>{line.lots === null ? '' : fmtInt(line.lots)}</TableCell>
          <TableCell className={NUMBER}>{fmtInt(line.units)}</TableCell>
          {context.withBroker && (
            <TableCell className={NUMBER}>
              <AtBroker card={card} line={line} context={context} />
            </TableCell>
          )}
          <TableCell className={NUMBER}>{line.average_price === null ? <span className="text-muted-foreground">waiting</span> : fmtPrice(line.average_price)}</TableCell>
          <TableCell className={NUMBER}>
            <Ltp line={line} marketOpen={context.marketOpen} waitingFor={waitingFor} />
          </TableCell>
          <TableCell className="pr-4 text-right">{line.waiting ? <span className="text-muted-foreground">no fill yet</span> : <Pl value={line.pnl} />}</TableCell>
        </>
      )}
    </TableRow>
  )
}

const NOTE_ICON = { roll: CalendarClockIcon, waiting: HourglassIcon, missing: CircleXIcon, other: CircleXIcon, differs: CircleXIcon, hedge: null } as const

function NoteRow({ kind, text, columns }: { kind: PositionNote['kind'] | 'differs'; text: string; columns: number }) {
  const Icon = NOTE_ICON[kind]
  const bad = kind === 'missing' || kind === 'other' || kind === 'differs'
  return (
    <TableRow className="hover:bg-transparent">
      <TableCell />
      <TableCell colSpan={columns - 1} className={cn('py-1 pr-4 text-[11px] whitespace-normal text-muted-foreground', bad && 'text-destructive')}>
        <span className="inline-flex items-start gap-1.5">
          {Icon && <Icon aria-hidden="true" className="mt-0.5 size-3 flex-none" />}
          <span>{text}</span>
        </span>
      </TableCell>
    </TableRow>
  )
}

/** One run: its head row with its mode, state and subtotal, its lines in the order call, put, hedge, and their notes. */
function RunGroup({ card, context, onOpenRun }: { card: RunCard; context: Context; onOpenRun: (runId: string) => void }) {
  const columns = context.withBroker ? 9 : 8
  const state = groupState(card, context.today)
  const notes = positionNotes(card, context.today, context.orders)
  const holdsLegs = card.positions.some((p) => (p.kind === 'call_leg' || p.kind === 'put_leg') && !p.missing)
  const hasHedge = card.positions.some((p) => p.kind === 'hedge')
  const noteAfter = (after: PositionNote['after']) => notes.filter((n) => n.after === after).map((n, i) => <NoteRow key={`${after}:${i}`} kind={n.kind} text={n.text} columns={columns} />)
  const lastHedge = card.positions.findLastIndex((p) => p.kind === 'hedge')
  const subtotal = card.positions.length === 0 ? null : card.money.unknown ? <Pl value={null} /> : <Pl value={card.positions_open} />
  const differing = (line: PositionLine) => (card.mode === 'live' && context.match ? contractMatchOf(context.match, line) : undefined)
  return (
    <>
      <TableRow className="bg-foreground/[0.04] hover:bg-foreground/[0.04]" data-run={card.run_id}>
        <TableCell colSpan={columns - 1} className="py-1.5 pl-4">
          <span className="flex flex-wrap items-center gap-2">
            <RunLink label={card.label} onOpen={() => onOpenRun(card.run_id)} className="font-semibold" />
            <ModeBadge mode={card.mode} size="sm" />
            <Lamp tone={state.tone} word={state.word} title={card.light.words} />
            <span className="text-muted-foreground">{groupSub(card)}</span>
          </span>
        </TableCell>
        <TableCell className="pr-4 text-right">{subtotal}</TableCell>
      </TableRow>
      {card.positions.map((line, i) => {
        const c = differing(line)
        return (
          <Fragment key={`${line.kind}:${line.instrument_id}:${line.waiting}:${line.missing}`}>
            <LineRow card={card} line={line} context={context} />
            {c?.state === 'differs' && context.match && <NoteRow kind="differs" text={differsNote(c, context.match)} columns={columns} />}
            {line.waiting && noteAfter(line.instrument_id)}
            {i === lastHedge && noteAfter('hedge')}
          </Fragment>
        )
      })}
      {holdsLegs && !hasHedge && (
        <TableRow className="hover:bg-transparent">
          <TableCell className="pl-4">Hedge</TableCell>
          <TableCell colSpan={columns - 1} className="text-muted-foreground">
            {noHedgeLine(card)}
          </TableCell>
        </TableRow>
      )}
      {noteAfter('group')}
    </>
  )
}

/** The live runs' open P&L (9b B2): the sum of their own, unknown as soon as one is; never added to the paper ledger's. */
function liveOpen(live: RunCard[]): { value: string | null; unknown: boolean } {
  const holders = live.filter((r) => r.positions.length > 0)
  if (holders.some((r) => r.money.unknown)) return { value: null, unknown: true }
  return { value: sumAmounts(holders.map((r) => r.positions_open ?? '0')) ?? '0', unknown: false }
}

type Shown = { live: RunCard[]; paper: RunCard[]; showLive: boolean; showPaper: boolean }

type SummaryProps = { shown: Shown; accountName: string; ledgerOpen: string | null; published: RunsPublished; match: BrokerMatchView | undefined; nextMatch: string; missed: boolean; prices: PricesTile }

function Summary({ shown, accountName, ledgerOpen, published, match, nextMatch, missed, prices }: SummaryProps) {
  const runs = [...(shown.showLive ? shown.live : []), ...(shown.showPaper ? shown.paper : [])]
  const lines = runs.reduce((n, r) => n + r.positions.length, 0)
  const holds = (r: RunCard) => r.positions.some((p) => !p.waiting && !p.missing)
  const holding = runs.filter(holds)
  const waiting = runs.filter((r) => r.positions.some((p) => p.waiting)).length
  const nothing = runs.filter((r) => r.positions.length === 0).length
  const hedges = runs.some((r) => r.positions.some((p) => p.kind === 'hedge' && !p.waiting))
  const attention = runs.some((r) => r.state === 'needs_attention')
  const live = liveOpen(shown.live)
  const paperUnknown = shown.paper.some((r) => r.positions.length > 0 && r.money.unknown)
  const both = shown.showLive && shown.showPaper && shown.live.length > 0 && shown.paper.length > 0
  const onlyLive = shown.showLive && !shown.showPaper
  const differs = match?.outcome === 'differs' && shown.live.some((r) => r.state === 'needs_attention')
  const openSub = live.unknown || paperUnknown
    ? 'LTP as last seen'
    : shown.showLive && shown.live.length === 0 && onlyLive
      ? 'no live run'
      : both
        ? differs
          ? 'the live figure is the run’s record'
          : 'never added together'
        : attention
          ? onlyLive
            ? 'the live figure is the run’s record'
            : 'what the paper ledger holds'
          : waiting
            ? onlyLive
              ? 'a leg waiting at the broker counts nothing yet'
              : 'a leg waiting for its fill counts nothing yet'
            : lines === 0
              ? 'nothing open'
              : hedges
                ? 'legs and hedges'
                : 'legs only; no hedge held now'
  const modes = { live: holding.filter((r) => r.mode === 'live').length, paper: holding.filter((r) => r.mode === 'paper').length, only: onlyLive ? ('live' as const) : null }
  const linesSub = onlyLive && shown.live.length === 0 ? `no live run on ${accountName}` : openLinesSub(holding.length, waiting, nothing, modes)
  const brokerLamp = brokerMatchLamp(match, shown.live, nextMatch, missed)
  const paperLamp = lastMatchWords(published.last_match, shown.paper)
  const withLive = shown.showLive && (shown.live.length > 0 || onlyLive)
  const withPaper = shown.showPaper && (shown.paper.length > 0 || !withLive)
  const matchSub =
    withLive && withPaper
      ? brokerLamp.tone === 'ok' && paperLamp.tone === 'ok'
        ? 'live runs with the broker, paper runs with their record'
        : brokerLamp.tone !== 'ok'
          ? brokerLamp.sub
          : paperLamp.sub
      : withLive
        ? brokerLamp.sub
        : paperLamp.sub
  const open = (mode: TradingMode) =>
    mode === 'live' ? (
      shown.live.every((r) => r.positions.length === 0) ? <span className="font-mono tabular-nums">₹0.00</span> : <Pl value={live.value} />
    ) : shown.paper.every((r) => r.positions.length === 0) ? (
      <span className="font-mono tabular-nums">₹0.00</span>
    ) : (
      <Pl value={paperUnknown ? null : ledgerOpen} />
    )
  return (
    <Card className="py-3.5">
      <CardContent className="grid grid-cols-2 gap-x-3.5 gap-y-3 xl:grid-cols-4">
        <Tile name="Open P&L" sub={openSub}>
          <span className="flex flex-col">
            {withLive && <ModeLine mode="live">{open('live')}</ModeLine>}
            {withPaper && <ModeLine mode="paper">{open('paper')}</ModeLine>}
          </span>
        </Tile>
        <Tile name="Open lines" sub={linesSub}>
          <span className="font-mono tabular-nums">{fmtInt(lines)}</span>
        </Tile>
        <Tile name="Last match" sub={matchSub}>
          <span className="flex flex-col text-sm">
            {withLive && (
              <ModeLine mode="live">
                <Lamp tone={brokerLamp.tone} word={brokerLamp.word} title={`The live runs matched with the broker’s positions: ${brokerLamp.sub}`} />
              </ModeLine>
            )}
            {withPaper && (
              <ModeLine mode="paper">
                <Lamp tone={paperLamp.tone} word={`Paper ledger ${paperLamp.word}`} title={`Each paper run’s record matched with the paper ledger: ${paperLamp.sub}`} />
              </ModeLine>
            )}
          </span>
        </Tile>
        <Tile name="Prices" sub={prices.sub}>
          <Lamp tone={prices.tone} word={prices.word} title={`Market Data: ${prices.sub || prices.word}`} />
        </Tile>
      </CardContent>
    </Card>
  )
}

/** One total row per mode (9b B2): never one sum. */
function TotalRow({ mode, label, sub, value, columns }: { mode: TradingMode; label: string; sub: string; value: ReactNode; columns: number }) {
  return (
    <TableRow className="border-t font-medium hover:bg-transparent">
      <TableCell colSpan={columns - 1} className="pl-4">
        <ModeBadge mode={mode} size="xs" className="mr-1.5 align-[1px]" />
        {label} <span className="font-normal text-muted-foreground">· {sub}</span>
      </TableCell>
      <TableCell className="pr-4 text-right">{value}</TableCell>
    </TableRow>
  )
}

/** 9b B5: what the broker holds that no live run placed, as the last match read it: never counted for a run or in a total. */
function NotFromApp({ match, accountName, onInteractive }: { match: BrokerMatchView; accountName: string; onInteractive?: () => void }) {
  const rows = match.contracts.filter((c) => c.state === 'not_from_app')
  if (rows.length === 0) return null
  return (
    <Card className="gap-3 pb-0">
      <CardHeader>
        <CardTitle>At the broker, not from {brand.product}</CardTitle>
        <CardDescription>{`${accountName}’s positions that no live run placed, as the ${fmtTime(match.at)} match read them. Never counted for a run or in a total.`}</CardDescription>
        {onInteractive && (
          <CardAction>
            <Button variant="ghost" size="sm" onClick={onInteractive}>
              Interactive API
              <ArrowRightIcon data-icon="inline-end" />
            </Button>
          </CardAction>
        )}
      </CardHeader>
      <Table aria-label={`At the broker, not from ${brand.product}`}>
        <TableHeader>
          <TableRow>
            <TableHead className="pl-4">Contract</TableHead>
            <TableHead>Side</TableHead>
            <TableHead className="text-right">Lots</TableHead>
            <TableHead className="pr-4 text-right">Units at the broker</TableHead>
          </TableRow>
        </TableHeader>
        <TableBody>
          {rows.map((c) => {
            const units = Math.abs(c.broker_units)
            const lots = c.lot_size && units % c.lot_size === 0 ? fmtInt(units / c.lot_size) : '—'
            return (
              <TableRow key={`${c.segment}-${c.instrument_id}`}>
                <TableCell className="pl-4 font-mono">{c.contract}</TableCell>
                <TableCell>
                  <span className={c.broker_units > 0 ? 'text-success' : 'text-destructive'}>{c.broker_units > 0 ? 'Bought' : 'Sold'}</span>
                </TableCell>
                <TableCell className={NUMBER}>{lots}</TableCell>
                <TableCell className={cn(NUMBER, 'pr-4')}>{signedUnits(c.broker_units)}</TableCell>
              </TableRow>
            )
          })}
        </TableBody>
      </Table>
    </Card>
  )
}

export type PositionsScreenProps = {
  published?: RunsPublished
  error: unknown
  /** the header's client account; null when there is none */
  accountId: string | null
  /** today's open orders on the account, paper and live, for the legs waiting for their fill (rule B3; 9b B3) */
  openOrders: RunOrderRow[]
  prices: PricesTile
  /** the Mode filter (9b A2) */
  mode: ModeFilter
  dbDown: boolean
  today: string
  onMode: (mode: ModeFilter) => void
  onRetry: () => void
  /** opens the run on Running strategies; `check` opens its Check positions too (rule B5; 9b B4) */
  onOpenRun: (runId: string, check?: boolean) => void
  onRunning: () => void
  onNewRun: () => void
  onAccounts: () => void
  onInteractive?: () => void
}

/** The page without its data sources, so every state can be drawn from plain values (tests). */
export function PositionsScreen(props: PositionsScreenProps) {
  const { published, error, accountId, openOrders, prices, mode, dbDown, today, onMode, onRetry, onOpenRun, onRunning, onNewRun, onAccounts, onInteractive } = props
  const ledger = published?.ledgers.find((l) => l.account_id === accountId) ?? null
  const accountName = ledger?.account_name ?? 'the client account'
  const mine = published?.runs.filter((r) => r.account_id === accountId) ?? []
  const following = mine.filter((r) => r.status !== 'stopped')
  const shown: Shown = { live: following.filter((r) => r.mode === 'live'), paper: following.filter((r) => r.mode === 'paper'), showLive: mode !== 'paper', showPaper: mode !== 'live' }
  // in the order of Running strategies, each run with its own mode (9b A1)
  const runs = following.filter((r) => (r.mode === 'live' ? shown.showLive : shown.showPaper))
  const holders = runs.filter((r) => r.positions.length > 0)
  const unknown = holders.some((r) => r.money.unknown)
  const attention = runs.filter((r) => r.state === 'needs_attention')
  const marketOpen = published?.market_open ?? true
  const match = published?.broker_matches.find((m) => m.account_id === accountId)
  const nextMatch = nextMatchWords(match, marketOpen)
  const old = published?.at ? brokerFiguresOld(match, published.at) : null
  const noLiveRun = mode === 'live' && !hasLiveRun(mine)
  const liveShown = runs.filter((r) => r.mode === 'live')
  const paperShown = runs.filter((r) => r.mode === 'paper')
  const withBroker = liveShown.length > 0
  const columns = withBroker ? 9 : 8
  const context: Context = { today, marketOpen, orders: openOrders, match, nextMatch, old, withBroker }
  const live = liveOpen(liveShown)
  const liveWaiting = liveShown.some((r) => r.positions.some((p) => p.waiting))
  const liveDiffers = liveShown.some((r) => r.attention?.code === 'broker_differs')
  const liveSub = live.unknown
    ? 'unknown until prices are back'
    : liveDiffers && match
      ? `the run’s record; the broker differs since ${fmtTime(match.at)}`
      : liveWaiting
        ? 'a leg waiting at the broker counts no P&L'
        : match && match.outcome === 'matched'
          ? `the broker’s figures matched at ${fmtTime(match.at)}`
          : 'from the live fills'
  const paperWaiting = paperShown.some((r) => r.positions.some((p) => p.waiting))
  const paperAttention = paperShown.some((r) => r.state === 'needs_attention')
  const paperUnknown = paperShown.some((r) => r.positions.length > 0 && r.money.unknown)
  const paperSub = paperUnknown
    ? 'unknown until prices are back'
    : paperWaiting
      ? 'a leg waiting for its fill counts no P&L'
      : paperAttention
        ? 'the paper ledger’s lines, held or not as the record says'
        : 'the same as Paper trading’s open P&L'
  const description = unknown
    ? 'LTP as last seen: P&L unknown'
    : mode === 'live'
      ? 'Live runs only. Paper runs show with All or Paper.'
      : mode === 'paper'
        ? 'Grouped by run, in the order of Running strategies. Stopped runs hold nothing and are left out.'
        : 'Grouped by run, in the order of Running strategies; each run with its mode. Paper and live are never added together. Stopped runs hold nothing and are left out.'
  const emptyKind = mode === 'all' ? '' : `${mode} `
  return (
    <div className="mx-auto flex w-full max-w-[1280px] flex-col gap-4 p-4">
      {dbDown && published && <DatabaseDown since={published.at} body="The last figures stay, dimmed. No order is sent while it is down." />}
      <PageHeader
        title="Positions"
        description={`Open legs and hedges of the runs on ${accountName}: paper runs from the paper ledger, live runs from the broker’s fills. P&L before charges. Times IST.`}
        actions={<ModePicker value={mode} onChange={onMode} />}
      />
      {published && unknown && (
        <DangerAlert>
          <WifiOffIcon />
          <AlertTitle>P&amp;L unknown{prices.downSince ? `: Market Data down since ${fmtTime(prices.downSince)}` : ': no live price'}</AlertTitle>
          <AlertDescription>LTP as last seen, with its time. Nothing new opens and max loss cannot act until prices are back. Market Data reconnects by itself.</AlertDescription>
        </DangerAlert>
      )}
      {attention.map((card) => {
        // 9b B4: a live run the broker differs from names the contract, the time and what to do
        const broker = card.mode === 'live' && card.attention?.code === 'broker_differs' ? differsBanner(card, match) : null
        return (
          <DangerAlert key={card.run_id}>
            {broker ? <TriangleAlertIcon /> : <CircleAlertIcon />}
            <AlertTitle>{broker ? broker.title : `${card.label} needs attention`}</AlertTitle>
            <AlertDescription>
              {broker ? broker.body : `${card.attention?.words ?? 'Its record and the paper ledger differ'}. Nothing is sent for this run until you check its positions: take them as the run’s record, or square them off.`}
            </AlertDescription>
            <AlertAction>
              <Button size="sm" variant="outline" onClick={() => onOpenRun(card.run_id, true)}>
                <ListChecksIcon data-icon="inline-start" />
                Check positions…
              </Button>
            </AlertAction>
          </DangerAlert>
        )
      })}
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
          <Summary
            shown={shown}
            accountName={accountName}
            ledgerOpen={ledger.open}
            published={published}
            match={match}
            nextMatch={nextMatch}
            missed={marketOpen && old !== null && match?.outcome !== 'not_read'}
            prices={prices}
          />
          {noLiveRun ? (
            <Card className="py-0">
              <NoLiveRun accountName={accountName} paperRows="The paper runs" onNewRun={onNewRun} />
            </Card>
          ) : holders.length === 0 ? (
            <Card>
              <CardHeader>
                <CardTitle>Open legs and hedges</CardTitle>
              </CardHeader>
              <Empty className="py-6">
                <EmptyHeader>
                  <EmptyMedia variant="icon">
                    <LayersIcon />
                  </EmptyMedia>
                  <EmptyTitle>{mode === 'paper' ? `Nothing is open on ${accountName}’s paper ledger` : mode === 'live' ? `No live run holds anything on ${accountName}` : `Nothing is open on ${accountName}`}</EmptyTitle>
                  <EmptyDescription>
                    {runs.length === 0
                      ? `No ${emptyKind}run is following on this account. A run’s legs and hedge show here from its first entry.`
                      : `${runs.length === 1 ? `${runs[0]?.label} holds` : `Its ${fmtInt(runs.length)} ${emptyKind}runs hold`} nothing now. A run’s legs and hedge show here from its next entry.`}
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
                <CardDescription>{description}</CardDescription>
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
                    {withBroker && (
                      <TableHead className="text-right" title="Signed units at the broker at the last minute match: + bought, − sold">
                        At the broker
                      </TableHead>
                    )}
                    <TableHead className="text-right">Avg price</TableHead>
                    <TableHead className="text-right">LTP</TableHead>
                    <TableHead className="pr-4 text-right">P&amp;L</TableHead>
                  </TableRow>
                </TableHeader>
                <TableBody>
                  {runs.map((card) => (
                    <RunGroup key={card.run_id} card={card} context={context} onOpenRun={onOpenRun} />
                  ))}
                  {liveShown.length > 0 && <TotalRow mode="live" label="Open P&L, live runs" sub={liveSub} value={<Pl value={live.value} />} columns={columns} />}
                  {paperShown.length > 0 && <TotalRow mode="paper" label="Open P&L, paper runs" sub={paperSub} value={<Pl value={paperUnknown ? null : ledger.open} />} columns={columns} />}
                </TableBody>
              </Table>
            </Card>
          )}
          {shown.showLive && match && <NotFromApp match={match} accountName={accountName} onInteractive={onInteractive} />}
          <p className="text-muted-foreground">Interactive API shows {accountName}’s own book at the broker: its positions with the broker’s prices, its order book and its margin.</p>
        </div>
      )}
    </div>
  )
}

const PREFS = { mode: 'all' as ModeFilter }
const VALID = { mode: isModeFilter }

export function PositionsPage() {
  const q = useRuns()
  const [account] = usePickedAccount()
  const accountId = account?.account_id ?? null
  const [prefs, setPrefs] = useScreenPrefs('positions', PREFS, VALID)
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
      mode={prefs.mode}
      dbDown={health?.database.state === 'down'}
      today={today}
      onMode={(next) => setPrefs({ mode: next })}
      onRetry={() => void q.refetch()}
      onOpenRun={(runId, check) => workspace.openLink(`/running?run=${runId}${check ? '&check=1' : ''}`)}
      onRunning={() => workspace.open('/running')}
      onNewRun={() => workspace.open('/new-run')}
      onAccounts={() => workspace.open('/accounts')}
      onInteractive={() => workspace.open('/interactive')}
    />
  )
}
