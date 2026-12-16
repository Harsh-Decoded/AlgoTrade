// The Interactive API page's cards (brief ALG-6 part 6b, approved preview docs/design/screens/interactive-api): the
// banner, the session, margin and position-match cards, the broker's order book and positions (read-only), the
// session log, and the card shown before any client account exists.
import type { ReactNode } from 'react'
import { ArrowRightIcon, CircleXIcon, GitCompareArrowsIcon, LayersIcon, ListIcon, LockIcon, LogInIcon, RefreshCwIcon, ScrollTextIcon, TriangleAlertIcon, UsersIcon, WalletIcon } from 'lucide-react'
import { AlertAction, AlertDescription, AlertTitle } from '@/components/ui/alert'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'
import { Empty, EmptyContent, EmptyDescription, EmptyHeader, EmptyMedia, EmptyTitle } from '@/components/ui/empty'
import { Skeleton } from '@/components/ui/skeleton'
import { Spinner } from '@/components/ui/spinner'
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from '@/components/ui/table'
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip'
import { providerWord, segmentsText } from '@/components/app/accountWords'
import { StatusBadge } from '@/components/app/badges'
import {
  instrumentWords,
  keyWords,
  lastCheckWords,
  lastMarginWords,
  logBadge,
  logTime,
  orderStatusBadge,
  orderTypeWords,
  quantityWords,
  rupees,
  sessionStatus,
  sessionText,
  sideWord,
  signedAmount,
  type Banner,
} from '@/components/app/brokerWords'
import { KeyValues } from '@/components/app/data'
import { ErrorState, LoadingRows } from '@/components/app/states'
import { DangerAlert, WarningAlert } from '@/components/app/surfaces'
import { brand } from '@/lib/brand'
import type { AccountView, BrokerView, OrderRow, PositionRow, SessionLogRow } from '@/lib/engine/types'
import { fmtClock, fmtPrice, fmtTime } from '@/lib/format'
import { cn } from '@/lib/utils'

/** A card's small empty state: an icon, what belongs here and why it is empty. */
function SmallEmpty({ icon, title, children, action }: { icon: ReactNode; title: string; children: ReactNode; action?: ReactNode }) {
  return (
    <Empty className="gap-2 py-4">
      <EmptyHeader>
        <EmptyMedia variant="icon">{icon}</EmptyMedia>
        <EmptyTitle>{title}</EmptyTitle>
        <EmptyDescription>{children}</EmptyDescription>
      </EmptyHeader>
      {action && <EmptyContent>{action}</EmptyContent>}
    </Empty>
  )
}

/** "From 11:24:30 IST; the last refresh failed." in a card's header while a refresh fails. */
const staleNote = (at: string) => <span className="text-warning">From {fmtClock(at)}; the last refresh failed.</span>

/** A figure with its sign coloured, and the sign in the text too (standard 17.7, 17.19). */
function Signed({ value }: { value: string | null }) {
  const { text, direction } = signedAmount(value)
  return <span className={cn('font-mono tabular-nums', direction === 'up' && 'text-success', direction === 'down' && 'text-destructive')}>{text}</span>
}

/** The muted "none" of an empty price cell. */
const none = <span className="text-muted-foreground">none</span>

/** Placed by: never one of the app's strategy runs until live trading places orders; paper orders stay in the paper ledger (rule C4). */
function PlacedBy({ fromApp }: { fromApp: boolean }) {
  if (fromApp) return <StatusBadge tone="accent">{brand.product}</StatusBadge>
  return (
    <Tooltip>
      <TooltipTrigger render={<span />}>
        <StatusBadge tone="neutral">Not from {brand.product}</StatusBadge>
      </TooltipTrigger>
      <TooltipContent>No {brand.product} strategy tag: never counted as a strategy’s position (addendum C.10)</TooltipContent>
    </Tooltip>
  )
}

/** The banner over the page: today's login needed, a session the broker ended, or a refresh that failed. */
export function PageBanner({ banner, onLogIn, onTryNow, loginUnderWay, tryingNow }: { banner: Banner; onLogIn: () => void; onTryNow: () => void; loginUnderWay: boolean; tryingNow: boolean }) {
  const Box = banner.tone === 'destructive' ? DangerAlert : WarningAlert
  const Icon = banner.tone === 'destructive' ? CircleXIcon : TriangleAlertIcon
  return (
    <Box role={banner.tone === 'destructive' ? 'alert' : 'status'}>
      <Icon />
      <AlertTitle>{banner.title}</AlertTitle>
      <AlertDescription>{banner.text}</AlertDescription>
      <AlertAction>
        {banner.action === 'log_in' ? (
          <Button size="sm" disabled={loginUnderWay} onClick={onLogIn}>
            <LogInIcon data-icon="inline-start" />
            Log in
          </Button>
        ) : (
          <Button size="sm" variant="outline" disabled={tryingNow} onClick={onTryNow}>
            {tryingNow ? <Spinner data-icon="inline-start" /> : <RefreshCwIcon data-icon="inline-start" />}
            Try now
          </Button>
        )}
      </AlertAction>
    </Box>
  )
}

/** Rule C1: login status, provider, server, client, session, last check, segments and where the keys are. */
export function SessionCard({ account, view, today, keyStore }: { account: AccountView; view?: BrokerView; today: string; keyStore: 'system' | 'memory' }) {
  const status = sessionStatus(account, today)
  const check = lastCheckWords(view?.last_check ?? null)
  const loggedIn = account.state.state === 'logged_in'
  return (
    <Card className="gap-3">
      <CardHeader>
        <CardTitle className="text-sm">Session</CardTitle>
      </CardHeader>
      <KeyValues
        className="pb-1"
        rows={[
          {
            name: 'Status',
            value: (
              <>
                <StatusBadge tone={status.tone}>{status.word}</StatusBadge>
                {status.note && <span className="text-muted-foreground">{status.note}</span>}
              </>
            ),
          },
          { name: 'Provider', value: providerWord(account.provider) },
          { name: 'Server', value: <span className="font-mono wrap-anywhere">{account.server}</span> },
          {
            name: 'Client code',
            value: (
              <>
                <span className="font-mono">{account.client_code}</span>
                <span className="text-muted-foreground">{keyWords(account.key_kind)}</span>
              </>
            ),
          },
          { name: 'Session', value: <span className={loggedIn ? undefined : 'text-muted-foreground'}>{sessionText(account)}</span> },
          {
            name: 'Last check',
            value: (
              <span className={cn(check.tone === 'warn' && 'text-warning', check.tone === 'bad' && 'text-destructive')}>
                {check.time && <span className="font-mono">{check.time}</span>} {check.words}
              </span>
            ),
          },
          {
            name: 'Segments',
            value: account.segments.length ? segmentsText(account.segments) : <span className="text-muted-foreground">known after the next login</span>,
          },
          {
            name: 'Key and secret',
            value: (
              <>
                <LockIcon className="size-3.5 text-muted-foreground" aria-hidden="true" />
                {keyStore === 'memory' ? 'only in memory (development setting)' : 'in this computer’s key store'}
              </>
            ),
          },
        ]}
      />
    </Card>
  )
}

/** Rule C2: available margin (net margin available) with cash, collateral, margin used and the broker's MTM. */
export function MarginCard({ account, view, today }: { account: AccountView; view?: BrokerView; today: string }) {
  const margin = view?.margin ?? null
  const loggedIn = account.state.state === 'logged_in'
  const failedAt = view?.refresh_failed && margin ? margin.read_at : null
  return (
    <Card className="gap-3">
      <CardHeader>
        <CardTitle className="text-sm">Margin</CardTitle>
        {failedAt && <CardDescription>{staleNote(failedAt)}</CardDescription>}
      </CardHeader>
      {!loggedIn && (
        <SmallEmpty icon={<WalletIcon />} title="Log in to read the margin">
          {lastMarginWords(view?.last_margin ?? null, today)}
        </SmallEmpty>
      )}
      {loggedIn && !margin && (
        <div className="flex flex-col gap-2 px-4 pb-3" aria-busy="true" aria-label="Reading the margin">
          <Skeleton className="h-3 w-28" />
          <Skeleton className="h-7 w-40" />
          <Skeleton className="h-20" />
        </div>
      )}
      {loggedIn && margin && (
        <>
          <div className="flex flex-col gap-0.5 px-4">
            <span className="text-muted-foreground">Available margin</span>
            <span className="font-mono text-[22px] leading-tight font-semibold tracking-tight tabular-nums">{rupees(margin.available)}</span>
          </div>
          <KeyValues
            rows={[
              { name: 'Cash available', value: <span className="font-mono tabular-nums">{rupees(margin.cash_available)}</span> },
              { name: 'Collateral', value: <span className="font-mono tabular-nums">{rupees(margin.collateral)}</span> },
              { name: 'Margin used', value: <span className="font-mono tabular-nums">{rupees(margin.margin_used)}</span> },
              { name: 'MTM (broker)', value: <Signed value={margin.mtm} /> },
              {
                name: 'Read at',
                value: (
                  <span>
                    <span className="font-mono">{fmtTime(margin.read_at)}</span> IST · every 15 s on this page
                  </span>
                ),
              },
            ]}
          />
          <p className="px-4 pb-1 text-xs text-muted-foreground">The margin each order needs is checked against this before every order, from step 5 (safety rule 1).</p>
        </>
      )}
    </Card>
  )
}

/** Rule C5 (brief ALG-8): paper runs are matched with the paper ledger; live runs, later, with these positions. */
export function MatchCard() {
  return (
    <Card className="gap-3">
      <CardHeader>
        <CardTitle className="text-sm">Position match</CardTitle>
      </CardHeader>
      <SmallEmpty icon={<GitCompareArrowsIcon />} title="Paper runs are matched with the paper ledger">
        Every minute in market hours each paper run’s record is matched with the paper ledger (safety rule 6), not with these positions: paper orders never reach the broker.
        Live runs, later, are matched here.
      </SmallEmpty>
    </Card>
  )
}

/** The instrument cell: the contract's name, or the broker's segment and id with why it has no name. */
function Instrument({ row, named }: { row: Pick<PositionRow, 'contract' | 'segment' | 'instrument_id'> & { symbol?: string | null }; named: boolean }) {
  const words = instrumentWords(row)
  if (words.known) return <>{words.name}</>
  return (
    <span className="text-muted-foreground" title={named ? 'Not in today’s instrument list' : 'Today’s instrument list is not in use yet'}>
      <span className="font-mono">{words.name}</span>
    </span>
  )
}

function Quantity({ units, lotSize, signed = false }: { units: number; lotSize?: number; signed?: boolean }) {
  const q = quantityWords(units, lotSize, signed)
  return (
    <>
      <span className="font-mono tabular-nums">{q.units}</span>
      {q.lots && <span className="text-muted-foreground"> ({q.lots})</span>}
    </>
  )
}

function OrderRows({ rows, named }: { rows: OrderRow[]; named: boolean }) {
  return (
    <Table aria-label="Broker order book">
      <TableHeader>
        <TableRow>
          <TableHead className="pl-4">Time (IST)</TableHead>
          <TableHead>Broker order</TableHead>
          <TableHead>Instrument</TableHead>
          <TableHead>Side</TableHead>
          <TableHead className="text-right">Quantity</TableHead>
          <TableHead>Type</TableHead>
          <TableHead className="text-right">Avg price</TableHead>
          <TableHead>Status</TableHead>
          <TableHead className="pr-4">Placed by</TableHead>
        </TableRow>
      </TableHeader>
      <TableBody>
        {rows.map((o) => {
          const status = orderStatusBadge(o.status)
          const partly = o.filled_quantity > 0 && o.filled_quantity < o.quantity
          return (
            <TableRow key={o.order_id}>
              <TableCell className="pl-4 font-mono">{o.placed_at ? fmtTime(o.placed_at) : '—'}</TableCell>
              <TableCell className="font-mono">{o.order_id}</TableCell>
              <TableCell>
                <Instrument row={o} named={named} />
              </TableCell>
              <TableCell>
                <span className={cn('font-medium', o.side === 'buy' && 'text-success', o.side === 'sell' && 'text-destructive')}>{sideWord(o.side)}</span>
              </TableCell>
              <TableCell className="text-right">
                <Quantity units={o.quantity} lotSize={o.contract?.lot_size} />
                {partly && <span className="text-muted-foreground"> · {o.filled_quantity} filled</span>}
              </TableCell>
              <TableCell>{orderTypeWords(o)}</TableCell>
              <TableCell className="text-right font-mono tabular-nums">{o.average_price ? fmtPrice(o.average_price) : none}</TableCell>
              <TableCell>
                <span title={o.reason || undefined}>
                  <StatusBadge tone={status.tone}>{status.word}</StatusBadge>
                </span>
              </TableCell>
              <TableCell className="pr-4">
                <PlacedBy fromApp={o.from_app} />
              </TableCell>
            </TableRow>
          )
        })}
      </TableBody>
    </Table>
  )
}

/** Rule C3: today's orders at the broker for the client, newest first, read-only. */
export function OrdersCard({ account, view, viewError, onRetry }: { account: AccountView; view?: BrokerView; viewError: unknown; onRetry: () => void }) {
  const loggedIn = account.state.state === 'logged_in'
  const orders = view?.orders ?? null
  const client = account.client_code
  const description = !loggedIn
    ? 'Log in to see today’s orders.'
    : view?.refresh_failed && orders
      ? staleNote(orders.read_at)
      : `Today’s orders at the broker for ${client}, newest first. Refreshed every 10 s on this page.`
  return (
    <Card className="gap-3">
      <CardHeader>
        <CardTitle className="text-sm">Broker order book</CardTitle>
        <CardDescription>{description}</CardDescription>
      </CardHeader>
      <CardContent className="px-0">
        {!loggedIn && (
          <SmallEmpty icon={<ListIcon />} title="Not logged in">
            Orders show here once {account.name} is logged in.
          </SmallEmpty>
        )}
        {loggedIn && !orders && !viewError && <LoadingRows rows={3} rowHeight={30} />}
        {loggedIn && !view && <ErrorState error={viewError} what="Could not read the account at the broker" onRetry={onRetry} className="mx-4 w-auto" />}
        {loggedIn && orders && orders.rows.length === 0 && (
          <SmallEmpty icon={<ListIcon />} title="No orders today">
            Orders placed for {client} show here, from any app or terminal; {brand.product}’s paper runs place none.
          </SmallEmpty>
        )}
        {loggedIn && orders && orders.rows.length > 0 && <OrderRows rows={orders.rows} named={view?.contracts_named ?? false} />}
      </CardContent>
    </Card>
  )
}

/** Rule C3: the client's net positions at the broker, as the broker reports them, read-only. */
export function PositionsCard({ account, view }: { account: AccountView; view?: BrokerView }) {
  const loggedIn = account.state.state === 'logged_in'
  const positions = view?.positions ?? null
  const client = account.client_code
  const named = view?.contracts_named ?? false
  const description = !loggedIn
    ? 'Log in to see the positions.'
    : view?.refresh_failed && positions
      ? staleNote(positions.read_at)
      : `Net positions at the broker for ${client}, as the broker reports them.`
  return (
    <Card className="gap-3">
      <CardHeader>
        <CardTitle className="text-sm">Broker positions</CardTitle>
        <CardDescription>{description}</CardDescription>
      </CardHeader>
      <CardContent className="px-0">
        {!loggedIn && (
          <SmallEmpty icon={<LayersIcon />} title="Not logged in">
            Positions show here once {account.name} is logged in.
          </SmallEmpty>
        )}
        {loggedIn && !positions && view && <LoadingRows rows={2} rowHeight={30} />}
        {loggedIn && positions && positions.rows.length === 0 && (
          <SmallEmpty icon={<LayersIcon />} title="No positions">
            {client} holds nothing at the broker.
          </SmallEmpty>
        )}
        {loggedIn && positions && positions.rows.length > 0 && (
          <Table aria-label="Broker positions">
            <TableHeader>
              <TableRow>
                <TableHead className="pl-4">Instrument</TableHead>
                <TableHead>Product</TableHead>
                <TableHead className="text-right">Net quantity</TableHead>
                <TableHead className="text-right">Buy avg</TableHead>
                <TableHead className="text-right">Sell avg</TableHead>
                <TableHead className="text-right">MTM (broker)</TableHead>
                <TableHead className="pr-4">Placed by</TableHead>
              </TableRow>
            </TableHeader>
            <TableBody>
              {positions.rows.map((p) => (
                <TableRow key={`${p.segment}-${p.instrument_id}-${p.product}`}>
                  <TableCell className="pl-4">
                    <Instrument row={p} named={named} />
                  </TableCell>
                  <TableCell>{p.product}</TableCell>
                  <TableCell className="text-right">
                    <Quantity units={p.net_quantity} lotSize={p.contract?.lot_size} signed />
                  </TableCell>
                  <TableCell className="text-right font-mono tabular-nums">{p.buy_average ? fmtPrice(p.buy_average) : none}</TableCell>
                  <TableCell className="text-right font-mono tabular-nums">{p.sell_average ? fmtPrice(p.sell_average) : none}</TableCell>
                  <TableCell className="text-right">
                    <Signed value={p.mtm} />
                  </TableCell>
                  <TableCell className="pr-4">
                    <PlacedBy fromApp={p.from_app} />
                  </TableCell>
                </TableRow>
              ))}
              <TableRow className="font-medium">
                <TableCell colSpan={5} className="pl-4 font-normal text-muted-foreground">
                  Total
                </TableCell>
                <TableCell className="text-right">{positions.total_mtm === null ? none : <Signed value={positions.total_mtm} />}</TableCell>
                <TableCell className="pr-4" />
              </TableRow>
            </TableBody>
          </Table>
        )}
      </CardContent>
    </Card>
  )
}

/** Rule C6: logins, reminders and session problems for the account, any day, newest first. */
export function SessionLogCard({ account, rows, error, onRetry, today }: { account: AccountView; rows?: SessionLogRow[]; error: unknown; onRetry: () => void; today: string }) {
  return (
    <Card className="gap-3">
      <CardHeader>
        <CardTitle className="text-sm">Session log</CardTitle>
        <CardDescription>Logins, reminders and session problems for {account.name}, newest first (times IST).</CardDescription>
      </CardHeader>
      <CardContent className="px-0">
        {!rows && !error && <LoadingRows rows={4} />}
        {!rows && <ErrorState error={error} what="Could not read the session log" onRetry={onRetry} className="mx-4 w-auto" />}
        {rows && rows.length === 0 && (
          <SmallEmpty icon={<ScrollTextIcon />} title="Nothing yet">
            Logins, reminders, session checks that failed and sessions the broker ended show here.
          </SmallEmpty>
        )}
        {rows && rows.length > 0 && (
          <Table aria-label="Session log">
            <TableBody>
              {rows.map((r) => {
                const badge = logBadge(r.event, r.detail)
                return (
                  <TableRow key={r.event_id}>
                    <TableCell className="w-34 pl-4 font-mono" title={fmtClock(r.at)}>
                      {logTime(r.at, today)}
                    </TableCell>
                    <TableCell className="w-40">
                      <StatusBadge tone={badge.tone}>{badge.word}</StatusBadge>
                    </TableCell>
                    <TableCell className="pr-4 whitespace-normal text-muted-foreground">{r.detail}</TableCell>
                  </TableRow>
                )
              })}
            </TableBody>
          </Table>
        )}
      </CardContent>
    </Card>
  )
}

/** Before any client account exists. */
export function NoAccountCard({ onOpenAccounts }: { onOpenAccounts?: () => void }) {
  return (
    <Card className="gap-3">
      <CardHeader>
        <CardTitle className="text-sm">Client account</CardTitle>
      </CardHeader>
      <Empty className="py-6">
        <EmptyHeader>
          <EmptyMedia variant="icon">
            <UsersIcon />
          </EmptyMedia>
          <EmptyTitle>No client account yet</EmptyTitle>
          <EmptyDescription>
            Each strategy run trades for one client account. Add one in Connections &gt; Client accounts; its session, margin, orders and positions then show here.
          </EmptyDescription>
        </EmptyHeader>
        {onOpenAccounts && (
          <EmptyContent>
            <Button onClick={onOpenAccounts}>
              Open Client accounts
              <ArrowRightIcon data-icon="inline-end" />
            </Button>
          </EmptyContent>
        )}
      </Empty>
    </Card>
  )
}
