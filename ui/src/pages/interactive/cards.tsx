// The Interactive API page's cards (brief ALG-6 part 6b, approved preview docs/design/screens/interactive-api): the
// banner, the session, margin and position-match cards, the broker's order book and positions (read-only), the
// session log, and the card shown before any client account exists. Brief ALG-9 (approved preview
// docs/design/screens/live-trading/2026-12-17_v1_accounts_and_interactive_api_preview.html) adds the session's live
// trading row, the Position match card for the account's live runs (E6) and names the live run behind each order and
// position (E4).
import type { ReactNode } from 'react'
import { ArrowRightIcon, ArrowUpRightIcon, CircleXIcon, GitCompareArrowsIcon, LayersIcon, ListIcon, LockIcon, LogInIcon, RefreshCwIcon, ScrollTextIcon, TriangleAlertIcon, UsersIcon, WalletIcon } from 'lucide-react'
import { AlertAction, AlertDescription, AlertTitle } from '@/components/ui/alert'
import { Button } from '@/components/ui/button'
import { Card, CardAction, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'
import { Empty, EmptyContent, EmptyDescription, EmptyHeader, EmptyMedia, EmptyTitle } from '@/components/ui/empty'
import { Skeleton } from '@/components/ui/skeleton'
import { Spinner } from '@/components/ui/spinner'
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from '@/components/ui/table'
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip'
import { algoWords, nextLogin, providerWord, segmentsText } from '@/components/app/accountWords'
import { ModeBadge, StatusBadge } from '@/components/app/badges'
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
import { Lamp } from '@/components/app/lights'
import { attentionWords, placedByRun, positionRuns, type PositionMatchWords } from '@/components/app/matchWords'
import { ServerAddressText } from '@/components/app/serverAddress'
import { ErrorState, LoadingRows } from '@/components/app/states'
import { DangerAlert, WarningAlert } from '@/components/app/surfaces'
import { brand } from '@/lib/brand'
import type { AccountView, AccountsStatus, BrokerMatchView, BrokerView, OrderRow, PositionRow, RunCard, SessionLogRow } from '@/lib/engine/types'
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

/** Not placed by a strategy run: no run's tag on it (rule C4; paper orders stay in the paper ledger). */
function NotFromApp() {
  return (
    <Tooltip>
      <TooltipTrigger render={<span />}>
        <StatusBadge tone="neutral">Not from {brand.product}</StatusBadge>
      </TooltipTrigger>
      <TooltipContent>No {brand.product} strategy tag: never counted as a strategy’s position (addendum C.10)</TooltipContent>
    </Tooltip>
  )
}

/** Placed by (E4): the LIVE badge and the live run's name, with the order's tag when there is one. */
function LiveRun({ label, tag }: { label: string; tag?: string | null }) {
  return (
    <span className="inline-flex items-center gap-1.5 whitespace-nowrap">
      <ModeBadge mode="live" size="sm" />
      <span>{label}</span>
      {tag && <span className="font-mono text-muted-foreground">{tag}</span>}
    </span>
  )
}

/** An order's Placed by: the live run behind its tag, the run's number when the run is gone, or not from the app. */
function OrderPlacedBy({ row, runs }: { row: OrderRow; runs: RunCard[] }) {
  const run = placedByRun(row.run_number, runs)
  if (run) return <LiveRun label={run.label} tag={row.run_tag} />
  if (row.from_app) return <LiveRun label={`Run ${row.run_number ?? ''}`.trim()} tag={row.run_tag} />
  return <NotFromApp />
}

/** A position's Placed by: the live runs holding the contract at the last match, Differs when it differed, or not from the app. */
function PositionPlacedBy({ row, match, runs }: { row: PositionRow; match?: BrokerMatchView; runs: RunCard[] }) {
  const held = positionRuns(row, match, runs)
  if (held.differs) return <Lamp tone="bad" word="Differs" title={`${held.runs.map((r) => r.label).join(', ')}: what the run holds differs from the broker`} />
  if (held.runs.length > 0)
    return (
      <span className="flex flex-col gap-1">
        {held.runs.map((r) => (
          <LiveRun key={r.run_id} label={r.label} />
        ))}
      </span>
    )
  return <NotFromApp />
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

/** Rule C1: login status, provider, server, client, session, the next login and who makes it (brief ALG-25), last check,
 *  segments and where the keys are. */
export function SessionCard({ account, view, status, today }: { account: AccountView; view?: BrokerView; status: AccountsStatus; today: string }) {
  const login = sessionStatus(account, today, status.light.level === 'error')
  const check = lastCheckWords(view?.last_check ?? null)
  const loggedIn = account.state.state === 'logged_in'
  const algo = algoWords(account.algo)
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
                <StatusBadge tone={login.tone}>{login.word}</StatusBadge>
                {login.note && <span className="text-muted-foreground">{login.note}</span>}
              </>
            ),
          },
          { name: 'Provider', value: providerWord(account.provider) },
          { name: 'Server', value: <ServerAddressText address={account.server} className="wrap-anywhere" /> },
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
          { name: 'Next login', value: nextLogin(account, status.next_trading_day, today) },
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
          { name: 'Live trading', value: <span className={algo.set ? undefined : 'text-warning'}>{algo.words}</span> },
          {
            name: 'Key and secret',
            value: (
              <>
                <LockIcon className="size-3.5 text-muted-foreground" aria-hidden="true" />
                {status.key_store.kind === 'memory' ? 'only in memory (development setting)' : 'in this computer’s key store'}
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
          <p className="px-4 pb-1 text-xs text-muted-foreground">
            A live run checks the margin a trade needs against this, plus what its own close frees, before it sends an order (safety rule 1). When the broker’s
            calculator gives no figure, the order goes out without this check.
          </p>
        </>
      )}
    </Card>
  )
}

const NUMBER = 'text-right font-mono tabular-nums'

/** Rule C5 (brief ALG-8): paper runs are matched with the paper ledger; the account's live runs, with these positions (ALG-9 E6). */
export function MatchCard({ account, words, onOpenRun }: { account: AccountView; words: PositionMatchWords | null; onOpenRun: (runId: string) => void }) {
  if (!words)
    return (
      <Card className="gap-3">
        <CardHeader>
          <CardTitle className="text-sm">Position match</CardTitle>
        </CardHeader>
        <SmallEmpty icon={<GitCompareArrowsIcon />} title="Paper runs are matched with the paper ledger">
          Every minute in market hours each paper run’s record is matched with the paper ledger (safety rule 6), not with these positions: paper orders never reach the broker.
          A live run on {account.name} is matched here with the broker’s positions.
        </SmallEmpty>
      </Card>
    )
  const attention = words.attention.length ? attentionWords(words.attention.map((r) => r.label)) : null
  return (
    <Card className="gap-3">
      <CardHeader>
        <CardTitle className="text-sm">Position match</CardTitle>
        <CardDescription>Every minute in market hours (safety rule 6)</CardDescription>
        <CardAction>
          <Lamp tone={words.lamp.tone} word={words.lamp.word} title={words.lamp.title} />
        </CardAction>
      </CardHeader>
      {words.rows.length > 0 && (
        <Table aria-label="Live runs against the broker">
          <TableHeader>
            <TableRow>
              <TableHead className="pl-4">Contract</TableHead>
              <TableHead className="text-right">Live runs</TableHead>
              <TableHead className="text-right">Broker</TableHead>
              <TableHead className="pr-4 text-right">Difference</TableHead>
            </TableRow>
          </TableHeader>
          <TableBody>
            {words.rows.map((row) => (
              <TableRow key={row.key}>
                <TableCell className="pl-4 font-mono">{row.contract}</TableCell>
                <TableCell className={NUMBER}>{row.runs}</TableCell>
                <TableCell className={NUMBER}>{row.broker}</TableCell>
                <TableCell className={cn(NUMBER, 'pr-4', row.state === 'differs' && row.difference && 'font-medium text-destructive', row.state === 'sat_out' && 'font-sans text-muted-foreground')}>
                  {row.state === 'sat_out' ? 'orders out' : (row.difference ?? 'none')}
                </TableCell>
              </TableRow>
            ))}
          </TableBody>
        </Table>
      )}
      {words.notRead && (
        <p className="px-4 text-warning">
          The broker’s positions could not be read: {words.notRead}. They are read again next minute; the figures above are from the match before.
        </p>
      )}
      {attention ? (
        <div className="flex flex-col gap-2 px-4 pb-1">
          <WarningAlert role="alert">
            <TriangleAlertIcon />
            <AlertDescription>
              <span>
                <b className="font-semibold">{attention.title}</b> Nothing new opens on {attention.it}. Check positions on {attention.it === 'it' ? 'its run' : 'each run'} squares off
                what the broker holds for it or takes the broker’s position (Q-23).
              </span>
            </AlertDescription>
          </WarningAlert>
          <div>
            <Button size="sm" variant="outline" onClick={() => onOpenRun(words.attention[0]!.run_id)}>
              Running strategies
              <ArrowUpRightIcon data-icon="inline-end" />
            </Button>
          </div>
        </div>
      ) : (
        <KeyValues
          className="pb-1"
          rows={[
            {
              name: 'Live runs',
              value: (
                <span className="flex flex-col gap-1">
                  {words.liveRuns.map((r) => (
                    <span key={r.run_id} className="inline-flex flex-wrap items-center gap-1.5">
                      {r.label} <ModeBadge mode="live" size="sm" /> · {r.lots}
                    </span>
                  ))}
                </span>
              ),
            },
            ...(words.notFromApp ? [{ name: `Not from ${brand.product}`, value: `${words.notFromApp}: listed below, never counted for a run` }] : []),
            { name: 'Paper runs', value: words.paperRuns },
            { name: 'Next', value: <span className={/^\d/.test(words.next) ? 'font-mono' : undefined}>{words.next}</span> },
          ]}
        />
      )}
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

function OrderRows({ rows, named, runs }: { rows: OrderRow[]; named: boolean; runs: RunCard[] }) {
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
                <OrderPlacedBy row={o} runs={runs} />
              </TableCell>
            </TableRow>
          )
        })}
      </TableBody>
    </Table>
  )
}

/** Rule C3: today's orders at the broker for the client, newest first, read-only. */
export function OrdersCard({ account, view, viewError, runs, onRetry }: { account: AccountView; view?: BrokerView; viewError: unknown; runs: RunCard[]; onRetry: () => void }) {
  const loggedIn = account.state.state === 'logged_in'
  const orders = view?.orders ?? null
  const client = account.client_code
  const description = !loggedIn
    ? 'Log in to see today’s orders.'
    : view?.refresh_failed && orders
      ? staleNote(orders.read_at)
      : `Today’s orders at the broker for ${client}, newest first. Refreshed every 10 s on this page; a live run reads it every second while its orders are out.`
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
            Orders placed for {client} show here, from any app or terminal; {brand.product}’s live runs place theirs here, its paper runs none.
          </SmallEmpty>
        )}
        {loggedIn && orders && orders.rows.length > 0 && <OrderRows rows={orders.rows} named={view?.contracts_named ?? false} runs={runs} />}
      </CardContent>
    </Card>
  )
}

/** Rule C3: the client's net positions at the broker, as the broker reports them, read-only. */
export function PositionsCard({ account, view, match, runs }: { account: AccountView; view?: BrokerView; match?: BrokerMatchView; runs: RunCard[] }) {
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
                    <PositionPlacedBy row={p} match={match} runs={runs} />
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
