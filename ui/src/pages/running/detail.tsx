// The picked run on Running strategies (brief ALG-8 I1-I5; approved preview docs/design/screens/running-strategies):
// its head with the actions, the banner when something needs saying, the Signal, Money and Scheduled cards, the
// position from the paper ledger and the event log with decision numbers. A position is never shown as held while its
// orders are out (addendum F.7); an unknown P&L says "unknown", never a guess (rule E6). A live run (brief ALG-9 G1,
// approved preview live-trading/running strategies) adds its Broker match line, its live orders in the Signal card,
// what the broker holds beside each line and every order at the broker in its event log.
import type { ReactNode } from 'react'
import {
  ArrowLeftRightIcon,
  ArrowRightIcon,
  BellRingIcon,
  CalendarClockIcon,
  CircleCheckIcon,
  CircleDotIcon,
  CircleXIcon,
  CopyPlusIcon,
  HourglassIcon,
  ListChecksIcon,
  LogInIcon,
  OctagonXIcon,
  PauseIcon,
  PencilIcon,
  PlayIcon,
  PowerIcon,
  RadioIcon,
  RefreshCwIcon,
  ScaleIcon,
  ShieldIcon,
  TriangleAlertIcon,
  WalletIcon,
  WifiOffIcon,
  type LucideIcon,
} from 'lucide-react'
import { AlertAction, AlertDescription, AlertTitle } from '@/components/ui/alert'
import { Button } from '@/components/ui/button'
import { Card, CardAction, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'
import { Skeleton } from '@/components/ui/skeleton'
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from '@/components/ui/table'
import { DANGER_OUTLINE } from '@/components/app/ask'
import { ChainLink } from '@/components/app/chainLink'
import { LastPrice, OrderSide, Pl, SideText } from '@/components/app/runParts'
import { ModeBadge } from '@/components/app/badges'
import { KeyValues } from '@/components/app/data'
import { Lamp } from '@/components/app/lights'
import {
  atTheBroker,
  brokerMatchWords,
  eventTrigger,
  foldedFrom,
  eventTime,
  headWords,
  holdsWords,
  lastMessageWords,
  legWords,
  lightTone,
  livePositionLamp,
  lotsWords,
  maxLossUsedWords,
  noHedgeWords,
  sideSinceWords,
  signalLamp,
  signedPoints,
  startSettingWords,
  watchWords,
  whenWords,
  type Banner,
  type BannerAction,
  type BannerIcon,
} from '@/components/app/runWords'
import { ErrorState } from '@/components/app/states'
import { DangerAlert, WarningAlert } from '@/components/app/surfaces'
import type { EventView, PositionLine, RunCard } from '@/lib/engine/types'
import { fmtDayTime, fmtPrice, istDay } from '@/lib/format'
import { cn } from '@/lib/utils'

/** What can be done to the picked run; each opens a dialog or acts at once. */
export type RunActions = {
  pause: (card: RunCard) => void
  resume: (card: RunCard) => Promise<void>
  modify: (card: RunCard) => void
  stop: (card: RunCard) => void
  checkPositions: (card: RunCard) => void
  startCopy: (card: RunCard) => void
  /** a banner's button: the login, Paper trading or Market Data */
  open: (action: BannerAction, card: RunCard) => void
  /** a decision number: its whole chain on Logs and alerts (brief ALG-8c C4) */
  openChain: (decisionId: number) => void
}

export function DetailHead({ card, actions, today, dim = false }: { card: RunCard; actions: RunActions; today: string; dim?: boolean }) {
  const stopped = card.status === 'stopped'
  const paused = card.status === 'paused'
  const resumable = paused && card.state !== 'needs_attention' && card.status_reason !== 'modifying'
  return (
    <div className="flex items-start gap-3">
      <div className="min-w-0">
        <div className="flex flex-wrap items-center gap-2">
          <h2 className="text-xl leading-tight font-semibold">{card.label}</h2>
          <ModeBadge mode={card.mode} size="sm" />
          <Lamp tone={lightTone(card.light.tone)} word={headWords(card, today)} title={card.state_words} />
        </div>
        <p className="mt-1 text-muted-foreground">
          {card.strategy_name} on {card.instrument} · {card.account_name}
          {card.mode === 'live' ? ' at the broker' : ''} · {lotsWords(card.lots, card.units)} · started {fmtDayTime(card.started_at)}
        </p>
      </div>
      {!dim && (
        <div className="ml-auto flex flex-none items-center gap-1.5">
          {stopped ? (
            <Button variant="outline" onClick={() => actions.startCopy(card)}>
              <CopyPlusIcon data-icon="inline-start" />
              Start a copy
            </Button>
          ) : (
            <>
              {paused ? (
                <Button variant="outline" disabled={!resumable} onClick={() => void actions.resume(card)}>
                  <PlayIcon data-icon="inline-start" />
                  Resume
                </Button>
              ) : (
                <Button variant="outline" disabled={card.state === 'needs_attention'} onClick={() => actions.pause(card)}>
                  <PauseIcon data-icon="inline-start" />
                  Pause signals
                </Button>
              )}
              <Button variant="outline" disabled={card.modify_pending || card.state === 'needs_attention'} onClick={() => actions.modify(card)}>
                <PencilIcon data-icon="inline-start" />
                Modify
              </Button>
              <span className="mx-1.5 h-6 w-px bg-border" aria-hidden="true" />
              <Button variant="outline" className={DANGER_OUTLINE} onClick={() => actions.stop(card)}>
                <OctagonXIcon data-icon="inline-start" />
                Stop &amp; square off
              </Button>
            </>
          )}
        </div>
      )}
    </div>
  )
}

const BANNER_ICON: Record<BannerIcon, LucideIcon> = {
  attention: TriangleAlertIcon,
  wallet: WalletIcon,
  hourglass: HourglassIcon,
  login: LogInIcon,
  late: BellRingIcon,
  prices: WifiOffIcon,
  paused: PauseIcon,
  stopped: OctagonXIcon,
  modify: PencilIcon,
}

const BANNER_BUTTON: Record<BannerAction, { label: (card: RunCard) => string; icon: LucideIcon; primary: boolean }> = {
  check_positions: { label: () => 'Check positions', icon: ListChecksIcon, primary: true },
  log_in: { label: (card) => `Log in to ${card.account_name}`, icon: LogInIcon, primary: true },
  paper_trading: { label: () => 'Paper trading', icon: WalletIcon, primary: false },
  market_data: { label: () => 'Market Data', icon: RadioIcon, primary: false },
}

export function RunBanner({ banner, card, actions }: { banner: Banner; card: RunCard; actions: RunActions }) {
  const Box = banner.tone === 'destructive' ? DangerAlert : WarningAlert
  const Icon = BANNER_ICON[banner.icon]
  const button = banner.action ? BANNER_BUTTON[banner.action] : null
  return (
    <Box role={banner.tone === 'destructive' ? 'alert' : 'status'} className={cn('px-3 py-2.5', button && 'pr-44')}>
      <Icon />
      <AlertTitle>{banner.title}</AlertTitle>
      <AlertDescription>{banner.body}</AlertDescription>
      {button && banner.action && (
        <AlertAction className="top-2.5 right-3">
          <Button
            size="sm"
            variant={button.primary ? 'default' : 'outline'}
            onClick={() => (banner.action === 'check_positions' ? actions.checkPositions(card) : actions.open(banner.action!, card))}
          >
            <button.icon data-icon="inline-start" />
            {button.label(card)}
          </Button>
        </AlertAction>
      )}
    </Box>
  )
}

/** A live run's match with its client account's positions at the broker (E2, E6), over its cards. */
export function BrokerMatchBar({ card, today }: { card: RunCard; today: string }) {
  const words = brokerMatchWords(card, today)
  if (!words) return null
  return (
    <div role="status" aria-label="Broker match" className="flex flex-wrap items-center gap-x-2.5 gap-y-1 rounded-lg bg-card px-3 py-2 ring-1 ring-foreground/10">
      <ScaleIcon aria-hidden="true" className="size-4 text-muted-foreground" />
      <span>Broker match</span>
      <Lamp tone={words.tone} word={words.word} title={`The run’s record against ${card.account_name}’s positions at the broker`} />
      <span className="text-xs text-muted-foreground">{words.more}</span>
    </div>
  )
}

/** One card of the three across: title, a line under it, its light on the right. */
function SmallCard({ title, description, aside, children }: { title: string; description?: string; aside?: ReactNode; children: ReactNode }) {
  return (
    <Card className="min-w-0 gap-3">
      <CardHeader>
        <CardTitle>{title}</CardTitle>
        {description && <CardDescription>{description}</CardDescription>}
        {aside && <CardAction>{aside}</CardAction>}
      </CardHeader>
      <CardContent className="flex flex-col gap-3">{children}</CardContent>
    </Card>
  )
}

export function SignalCard({ card, today, now, marketOpen }: { card: RunCard; today: string; now: number; marketOpen: boolean }) {
  const lamp = signalLamp(card, now, marketOpen)
  const since = sideSinceWords(card, today)
  const watching = card.status === 'following' && card.state !== 'needs_attention'
  return (
    <SmallCard title="Signal" aside={<Lamp {...lamp} />}>
      <div className="flex flex-col gap-0.5">
        <SideText side={card.signal.side} className="text-[26px] leading-tight font-semibold" />
        {since && <span className="text-muted-foreground">{card.status === 'stopped' ? 'the last message’s side' : since}</span>}
      </div>
      <KeyValues
        className="px-0"
        rows={[
          { name: 'Last message', value: lastMessageWords(card, today) },
          { name: card.status === 'stopped' ? 'Held' : 'Holds', value: holdsWords(card, today) },
          { name: 'Missing-signal', value: watching || card.status === 'stopped' ? watchWords(card.settings) : card.status === 'paused' ? 'Off while paused' : 'Off' },
          ...(card.status === 'stopped' ? [] : [{ name: 'Start setting', value: startSettingWords(card.settings.start_setting) }]),
          ...(card.live_orders ? [{ name: 'Live orders', value: card.live_orders.words }] : []),
        ]}
      />
    </SmallCard>
  )
}

function MoneyRow({ name, children }: { name: string; children: ReactNode }) {
  return (
    <div className="flex items-baseline justify-between gap-3 border-b border-border/60 py-1.5 last:border-b-0">
      <span className="text-muted-foreground">{name}</span>
      <span className="text-right">{children}</span>
    </div>
  )
}

/** "Before charges", and for a live run since when it is live: "Before charges · live since 09:58 today". */
function moneyDescription(card: RunCard, today: string): string {
  if (card.mode !== 'live') return 'Before charges'
  const when = whenWords(card.started_at, today)
  return `Before charges · live since ${when}${istDay(card.started_at) === today ? ' today' : ''}`
}

export function MoneyCard({ card, today }: { card: RunCard; today: string }) {
  const m = card.money
  const max = m.max_loss
  const percent = Math.min(100, m.max_loss_percent ?? 0)
  const points = m.points_since_entry === null ? null : signedPoints(m.points_since_entry)
  return (
    <SmallCard title="Money" description={moneyDescription(card, today)}>
      <div className="flex flex-col gap-0.5">
        <span className="text-muted-foreground">P&amp;L since start</span>
        <Pl value={m.unknown ? null : m.since_start} className="text-[26px] leading-tight font-semibold" />
      </div>
      <div className="flex flex-col">
        <MoneyRow name="Open trade">{!m.has_trade ? <span className="text-muted-foreground">none</span> : <Pl value={m.unknown ? null : m.trade} />}</MoneyRow>
        <MoneyRow name="Booked since start">
          <Pl value={m.booked} />
        </MoneyRow>
        {card.status !== 'stopped' && (
          <MoneyRow name="Points since entry">
            {points === null ? (
              <span className="text-muted-foreground">{m.has_trade ? 'unknown' : '—'}</span>
            ) : (
              <span className={cn('font-mono tabular-nums', points.tone === 'pos' && 'text-success', points.tone === 'neg' && 'text-destructive')}>{points.text}</span>
            )}
          </MoneyRow>
        )}
      </div>
      {max === null ? (
        <span className="text-muted-foreground">Max loss: none set</span>
      ) : (
        <div className="flex flex-col gap-1.5">
          <div className="flex justify-between gap-3">
            <span className="whitespace-nowrap text-muted-foreground">Max loss used</span>
            <span className="text-right tabular-nums">
              {maxLossUsedWords(m.max_loss_used, max, m.max_loss_percent)}
            </span>
          </div>
          <span aria-hidden="true" className="relative block h-1.5 overflow-hidden rounded-full bg-muted">
            <i className={cn('absolute inset-y-0 left-0', percent >= 100 ? 'bg-destructive' : percent >= 60 ? 'bg-warning' : 'bg-primary')} style={{ width: `${percent}%` }} />
          </span>
        </div>
      )}
    </SmallCard>
  )
}

export function ScheduleCard({ card, today }: { card: RunCard; today: string }) {
  const rows = card.schedule
  const none = card.status === 'stopped' ? 'Nothing: the run is stopped' : card.state === 'needs_attention' ? 'Timers are off until the positions are checked' : card.positions.length === 0 ? 'Nothing scheduled: it holds nothing' : 'Nothing scheduled'
  return (
    <SmallCard title="Scheduled" description="Times from this run’s settings">
      <div className="flex flex-col">
        {rows.length === 0 ? (
          <div className="grid grid-cols-[7.5rem_minmax(0,1fr)] gap-3 py-1.5">
            <span className="font-mono">—</span>
            <span>{none}</span>
          </div>
        ) : (
          rows.map((row, i) => (
            <div key={i} className="grid grid-cols-[7.5rem_minmax(0,1fr)] gap-3 border-b border-border/60 py-1.5 last:border-b-0">
              <span className={cn('font-mono', row.waits && 'text-warning')}>{row.waits ? 'Waiting' : whenWords(row.at, today, true)}</span>
              <span>{row.what}</span>
            </div>
          ))
        )}
      </div>
    </SmallCard>
  )
}

const NUMBER = 'text-right font-mono tabular-nums'

function PositionRow({ line, live }: { line: PositionLine; live: boolean }) {
  const broker = live ? atTheBroker(line) : null
  return (
    <TableRow className={cn(line.waiting && 'bg-warning/5')}>
      <TableCell>{legWords(line.kind)}</TableCell>
      <TableCell className="font-mono">{line.contract}</TableCell>
      <TableCell>{line.waiting ? <span className="text-warning">{line.side === 'bought' ? 'Buying' : 'Selling'}</span> : <OrderSide side={line.side} />}</TableCell>
      <TableCell className={NUMBER}>{line.lots ?? ''}</TableCell>
      <TableCell className={NUMBER}>{line.units.toLocaleString('en-IN')}</TableCell>
      <TableCell className={NUMBER}>{line.average_price === null ? <span className="text-muted-foreground">waiting</span> : fmtPrice(line.average_price)}</TableCell>
      <TableCell className={NUMBER}>
        <LastPrice line={line} />
      </TableCell>
      <TableCell className="text-right">{line.waiting ? <span className="text-muted-foreground">no fill yet</span> : <Pl value={line.pnl} />}</TableCell>
      {live && (
        <TableCell className={cn(NUMBER, broker?.differs && 'font-medium text-destructive')}>
          {broker?.text ?? ''}
          {broker?.differs && <span className="sr-only"> (differs from the run)</span>}
        </TableCell>
      )}
    </TableRow>
  )
}

export function PositionCard({ card, dim = false }: { card: RunCard; dim?: boolean }) {
  const lines = card.positions
  const hasHedge = lines.some((p) => p.kind === 'hedge')
  const holdsLegs = lines.some((p) => p.kind === 'call_leg' || p.kind === 'put_leg')
  const live = card.mode === 'live'
  const lamp = livePositionLamp(card)
  const columns = live ? 9 : 8
  const from = live ? `Both legs and the hedge, from the broker’s fills; units the broker holds on ${card.account_name} beside them` : 'Both legs and the hedge, from the paper ledger'
  return (
    <Card className="gap-3">
      <CardHeader>
        <CardTitle>Position</CardTitle>
        <CardDescription>{card.money.unknown ? 'LTP as last seen: P&L unknown' : from}</CardDescription>
        {lamp && (
          <CardAction>
            <Lamp {...lamp} />
          </CardAction>
        )}
      </CardHeader>
      {lines.length === 0 ? (
        <CardContent className="text-muted-foreground">{card.status === 'stopped' ? 'Holds nothing. Its records stay here; Start a copy opens New strategy run filled from it.' : 'Holds nothing.'}</CardContent>
      ) : (
        <Table className={cn(dim && 'opacity-60')}>
          <TableHeader>
            <TableRow>
              <TableHead className="pl-4">Leg</TableHead>
              <TableHead>Contract</TableHead>
              <TableHead>Side</TableHead>
              <TableHead className="text-right">Lots</TableHead>
              <TableHead className="text-right">Units</TableHead>
              <TableHead className="text-right">Avg price</TableHead>
              <TableHead className="text-right">LTP</TableHead>
              <TableHead className={cn('text-right', !live && 'pr-4')}>P&amp;L</TableHead>
              {live && <TableHead className="pr-4 text-right">At the broker</TableHead>}
            </TableRow>
          </TableHeader>
          <TableBody className="[&_td:first-child]:pl-4 [&_td:last-child]:pr-4">
            {lines.map((line) => (
              <PositionRow key={`${line.kind}:${line.instrument_id}`} line={line} live={live} />
            ))}
            {holdsLegs && !hasHedge && (
              <TableRow>
                <TableCell>Hedge</TableCell>
                <TableCell colSpan={columns - 1} className="font-mono text-muted-foreground">
                  {noHedgeWords(card)}
                </TableCell>
              </TableRow>
            )}
            <TableRow className="font-medium">
              <TableCell colSpan={7}>Open P&amp;L</TableCell>
              <TableCell className="text-right">
                <Pl value={card.money.unknown ? null : card.positions_open} />
              </TableCell>
              {live && <TableCell />}
            </TableRow>
          </TableBody>
        </Table>
      )}
    </Card>
  )
}

const EVENT_ICON: Record<string, LucideIcon> = {
  'run.no_action': RadioIcon,
  'run.message_ignored': RadioIcon,
  'run.message_kept': RadioIcon,
  'run.waiting': HourglassIcon,
  'run.preparing': ListChecksIcon,
  'run.preparation_dropped': HourglassIcon,
  'run.margin_refused': WalletIcon,
  'run.entering_long': ArrowRightIcon,
  'run.entering_short': ArrowRightIcon,
  'run.reversing_to_long': ArrowLeftRightIcon,
  'run.reversing_to_short': ArrowLeftRightIcon,
  'run.squaring_off': ArrowLeftRightIcon,
  'run.rolling': CalendarClockIcon,
  'run.step_filled': ArrowRightIcon,
  'order.filled': ArrowRightIcon,
  'run.held_long': CircleCheckIcon,
  'run.held_short': CircleCheckIcon,
  'run.flat': CircleCheckIcon,
  'run.buying_hedge': ShieldIcon,
  'run.selling_hedge': ShieldIcon,
  'run.hedge_held': ShieldIcon,
  'run.hedge_sold': ShieldIcon,
  'run.signals_late': BellRingIcon,
  'run.paused': PauseIcon,
  'run.resumed': PlayIcon,
  'run.stopped': OctagonXIcon,
  'run.started': PlayIcon,
  'run.restarted': PlayIcon,
  'run.modified': PencilIcon,
  'run.matched': ListChecksIcon,
  'run.position_taken': ListChecksIcon,
  'app.started': PowerIcon,
}

const EVENT_TONE: Record<EventView['tone'], string> = { ok: 'text-success', note: 'text-muted-foreground', warn: 'text-warning', error: 'text-destructive' }

/** An event line's decision numbers, each opening its whole chain (brief ALG-8c C4), and what started it. */
function EventRef({ event, onChain }: { event: EventView; onChain: (decisionId: number) => void }) {
  if (event.decision_id === null) return <span />
  const first = foldedFrom(event)
  return (
    <span className="font-mono text-muted-foreground">
      {first !== null && (
        <>
          <ChainLink id={first} onOpen={onChain} />
          {' … '}
        </>
      )}
      <ChainLink id={event.decision_id} onOpen={onChain} />
      {eventTrigger(event)}
    </span>
  )
}

/** A live order's line: sent (an arrow), cancelled (sent again or not) or rejected by the broker; a difference with the broker. */
const LIVE_ICON: Record<string, LucideIcon> = {
  'live.order': ArrowRightIcon,
  'live.order:cancel_sent': RefreshCwIcon,
  'live.order:cancelled': RefreshCwIcon,
  'live.order:rejected': CircleXIcon,
  'run.needs_attention:broker_differs': ScaleIcon,
}

/** The key of an event line's icon among the live ones: "live.order:rejected", "live.order". */
function liveIconKey(event: EventView): string {
  const own = `${event.event}:${event.reason ?? ''}`
  return own in LIVE_ICON ? own : event.event
}

function EventRow({ event, today, onChain }: { event: EventView; today: string; onChain: (decisionId: number) => void }) {
  const Icon = LIVE_ICON[liveIconKey(event)] ?? EVENT_ICON[event.event] ?? (event.tone === 'error' ? TriangleAlertIcon : CircleDotIcon)
  return (
    <li className="grid grid-cols-[9.5rem_1rem_minmax(0,1fr)_auto] items-start gap-x-2.5 border-b border-border/60 py-1.5 last:border-b-0">
      <span className="font-mono text-muted-foreground tabular-nums">{eventTime(event.at, today)}</span>
      <Icon aria-hidden="true" className={cn('mt-0.5 size-3.5', EVENT_TONE[event.tone])} />
      <div className="min-w-0">
        <div className={cn(event.tone === 'error' && 'text-destructive')}>{event.words}</div>
        {event.detail && <div className={event.detail_tone === 'warn' ? 'text-warning' : 'text-muted-foreground'}>{event.detail}</div>}
      </div>
      <EventRef event={event} onChain={onChain} />
    </li>
  )
}

export function EventLogCard({
  events,
  error,
  onRetry,
  today,
  onChain,
  live = false,
}: {
  events: EventView[] | undefined
  error: unknown
  onRetry: () => void
  today: string
  onChain: (decisionId: number) => void
  /** a live run's log also holds its orders at the broker */
  live?: boolean
}) {
  return (
    <Card className="gap-3">
      <CardHeader>
        <CardTitle>Event log</CardTitle>
        <CardDescription>
          {live
            ? 'Messages, orders at the broker, fills, hedges, matches and alerts, newest first. The decision number links each chain; repeated messages are folded into one line.'
            : 'Messages, orders, fills, rolls, hedges and alerts, newest first. The decision number links each chain; repeated messages are folded into one line.'}
        </CardDescription>
      </CardHeader>
      <CardContent>
        {error ? (
          <ErrorState error={error} onRetry={onRetry} what="Could not read the event log" />
        ) : !events ? (
          <div className="flex flex-col gap-2" aria-busy="true" aria-label="Loading">
            {[80, 64, 72].map((w) => (
              <Skeleton key={w} className="h-4" style={{ width: `${w}%` }} />
            ))}
          </div>
        ) : events.length === 0 ? (
          <p className="text-muted-foreground">Nothing yet.</p>
        ) : (
          <ol aria-label="Event log">
            {events.map((e, i) => (
              <EventRow key={`${e.at}:${i}`} event={e} today={today} onChain={onChain} />
            ))}
          </ol>
        )}
      </CardContent>
    </Card>
  )
}

/** The picked run while the page opens. */
export function DetailSkeleton() {
  return (
    <div className="flex min-w-0 flex-col gap-4" aria-busy="true" aria-label="Loading">
      <Skeleton className="h-5 w-2/5" />
      <div className="grid gap-4 lg:grid-cols-3">
        {[1, 2, 3].map((i) => (
          <Card key={i} className="gap-3">
            <CardHeader>
              <Skeleton className="h-4 w-24" />
            </CardHeader>
            <CardContent className="flex flex-col gap-2">
              <Skeleton className="h-3" />
              <Skeleton className="h-3 w-3/5" />
              <Skeleton className="h-3 w-3/4" />
            </CardContent>
          </Card>
        ))}
      </div>
    </div>
  )
}
