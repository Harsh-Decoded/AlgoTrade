// The Market Data page's cards (approved preview, state Connected and its variants): the connection, the stream (with
// its last tick, last candle, update count and PC clock check from the price book, brief ALG-5 part 5c) and today's
// instrument list side by side, and the connection log. The price cards are in prices.tsx.
import type { ReactNode } from 'react'
import { LockIcon } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from '@/components/ui/table'
import { StatusBadge } from '@/components/app/badges'
import { KeyValues, Meter, type KeyValue } from '@/components/app/data'
import { EmptyState, ErrorState } from '@/components/app/states'
import { clockWords, connectionBadge, listBadge, logTitle, streamBadge, updatesWords } from '@/components/app/marketWords'
import { ServerAddressText } from '@/components/app/serverAddress'
import type { LogRow, MarketDataStatus, PricesView } from '@/lib/engine/types'
import { fmtBytes, fmtClockMs, fmtDate, fmtDayTime, fmtHm, fmtInt, fmtLongDate, fmtShortDate, fmtTime } from '@/lib/format'
import { cn } from '@/lib/utils'
import { workspace } from '@/workspace/controller'

function Since({ text }: { text?: string }) {
  return text ? <span className="text-muted-foreground">{text}</span> : null
}

function SmallCard({ title, children }: { title: string; children: ReactNode }) {
  return (
    <Card className="gap-3 pb-3">
      <CardHeader>
        <CardTitle className="text-sm">{title}</CardTitle>
      </CardHeader>
      {children}
    </Card>
  )
}

export function ConnectionCard({ md }: { md: MarketDataStatus }) {
  const status = connectionBadge(md.connection)
  const session =
    md.connection.state === 'key_in_use_elsewhere' ? (
      <span className="text-destructive">ended by another login</span>
    ) : md.session ? (
      `valid until ${fmtDayTime(md.session.valid_until)}`
    ) : (
      <span className="text-muted-foreground">none</span>
    )
  const access = md.session?.access_ends ? (
    <>
      until {fmtLongDate(md.session.access_ends)}
      {md.session.access_ends_soon && <StatusBadge tone="warning">Ends soon</StatusBadge>}
    </>
  ) : (
    <span className="text-muted-foreground">not given by the server</span>
  )
  return (
    <SmallCard title="Connection">
      <KeyValues
        rows={[
          {
            name: 'Status',
            value: (
              <>
                <StatusBadge tone={status.tone}>{status.word}</StatusBadge>
                <Since text={status.since} />
              </>
            ),
          },
          { name: 'Provider', value: 'XTS' },
          { name: 'Server', value: <ServerAddressText address={md.server ?? '—'} className="break-all" /> },
          { name: 'Session', value: session },
          { name: 'API access', value: access },
          {
            name: 'Key and secret',
            value: (
              <>
                <LockIcon className="size-3.5" aria-hidden="true" />
                {md.key_store.kind === 'memory' ? 'in memory only (development)' : 'in this computer’s key store'}
              </>
            ),
          },
        ]}
      />
    </SmallCard>
  )
}

/**
 * "308 in use, up to 442 of 1,000" with its meter; "(spot only)" while no list streams options. The limit is known once
 * XTS has answered a subscription.
 */
function SubscriptionWords({ md }: { md: Pick<MarketDataStatus, 'subscriptions' | 'list'> }) {
  const s = md.subscriptions
  const spotOnly = s.in_use > 0 && md.list.state !== 'in_use'
  return (
    <>
      <span className="font-mono">{fmtInt(s.in_use)}</span> in use{spotOnly && ' (spot only)'}, up to <span className="font-mono">{fmtInt(s.busiest)}</span>
      {s.limit !== null ? (
        <>
          {' '}
          of <span className="font-mono">{fmtInt(s.limit)}</span>
          <Meter used={s.in_use} busiest={s.busiest} limit={s.limit} />
        </>
      ) : (
        <span className="text-muted-foreground">(limit known after the first subscription)</span>
      )}
    </>
  )
}

const NOT_YET = <span className="text-muted-foreground">none yet</span>
const READING = <span className="text-muted-foreground">—</span>

/** The Stream card's figures from the price book; a dash until the prices are read. */
function feedRows(md: MarketDataStatus, prices: PricesView | undefined): { tick: ReactNode; candle: ReactNode; updates: ReactNode; clock: ReactNode } {
  if (!prices) return { tick: READING, candle: READING, updates: READING, clock: READING }
  const f = prices.feed
  const updates = updatesWords(f, prices.market_open, md.stream.state === 'connected')
  const clock = clockWords(f.clock, prices.market_open)
  return {
    tick: f.last_tick_at ? (
      <>
        <span className="font-mono">{fmtClockMs(f.last_tick_at)}</span> IST
      </>
    ) : (
      NOT_YET
    ),
    candle: f.last_candle ? (
      <>
        <span className="font-mono">{fmtHm(f.last_candle.minute)}</span> IST ({f.last_candle.name}, 1 minute)
      </>
    ) : (
      NOT_YET
    ),
    updates: (
      <>
        {updates.count && <span className="font-mono">{updates.count}</span>}
        {updates.text}
      </>
    ),
    clock: <span className={cn(clock.tone === 'warning' && 'text-warning', clock.tone === 'destructive' && 'text-destructive')}>{clock.text}</span>,
  }
}

export function StreamCard({ md, prices }: { md: MarketDataStatus; prices?: PricesView }) {
  const status = streamBadge(md.stream)
  const feed = feedRows(md, prices)
  return (
    <SmallCard title="Stream">
      <KeyValues
        rows={[
          {
            name: 'Status',
            value: (
              <>
                <StatusBadge tone={status.tone}>{status.word}</StatusBadge>
                <Since text={status.since} />
              </>
            ),
          },
          { name: 'Last tick', value: feed.tick },
          { name: 'Last candle', value: feed.candle },
          { name: 'Updates', value: feed.updates },
          { name: 'Subscriptions', value: <SubscriptionWords md={md} /> },
          { name: 'PC clock', value: feed.clock },
        ]}
      />
    </SmallCard>
  )
}

export function ListCard({ md }: { md: MarketDataStatus }) {
  const l = md.list
  const badge = listBadge(l)
  const status: KeyValue = {
    name: 'Status',
    value: (
      <>
        <StatusBadge tone={badge.tone}>{badge.word}</StatusBadge>
        <Since text={badge.note} />
      </>
    ),
  }
  const lastDay = (day: string | null) => (day ? `${fmtDate(day)} (not used today)` : <span className="text-muted-foreground">none yet</span>)
  let rows: KeyValue[]
  switch (l.state) {
    case 'in_use':
      rows = [
        status,
        {
          name: 'Contracts',
          value: (
            <>
              <span className="font-mono">{fmtInt(l.contracts)}</span>
              <span className="text-muted-foreground">
                (NSE F&amp;O {fmtInt(l.contracts_nse)} · BSE F&amp;O {fmtInt(l.contracts_bse)})
              </span>
            </>
          ),
        },
        { name: 'Skipped rows', value: <span className="font-mono">{fmtInt(l.skipped_rows)}</span> },
        {
          name: 'Changes',
          value: (
            <>
              {l.previous_day ? `${fmtInt(l.changes)} since ${fmtShortDate(l.previous_day)}` : 'first list'}
              <Button variant="link" size="xs" className="h-auto px-0 text-xs/relaxed" onClick={() => workspace.open('/instruments')}>
                See Instruments
              </Button>
            </>
          ),
        },
        {
          name: 'Saved file',
          value: (
            <>
              <span className="font-mono">{l.file_name}</span>
              <span className="text-muted-foreground">{fmtBytes(l.file_bytes)}</span>
            </>
          ),
        },
      ]
      break
    case 'failing':
      rows = [
        status,
        { name: 'Last good list', value: lastDay(l.last_list_day) },
        { name: 'Tries today', value: <span className="font-mono">{fmtInt(l.tries)}</span> },
        { name: 'Last try', value: `${fmtTime(l.last_at)} IST: ${l.detail}` },
        { name: 'Next try', value: l.next_try_at ? <span className="font-mono">{fmtTime(l.next_try_at)} IST</span> : <span className="text-muted-foreground">when Market Data connects</span> },
      ]
      break
    case 'waiting':
      rows = [status, { name: 'Last list', value: lastDay(l.last_list_day) }]
      break
    case 'not_needed':
      rows = [status, { name: 'Last list', value: l.last_list_day ? fmtDate(l.last_list_day) : <span className="text-muted-foreground">none yet</span> }]
      break
    case 'downloading':
      rows = [status]
      break
  }
  return (
    <SmallCard title="Today’s instrument list">
      <KeyValues rows={rows} />
    </SmallCard>
  )
}

export function LogCard({ rows, error, onRetry }: { rows?: LogRow[]; error: unknown; onRetry: () => void }) {
  return (
    <Card className="gap-3 pb-1">
      <CardHeader>
        <CardTitle className="text-sm">Connection log</CardTitle>
        <CardDescription>Today, newest first. Every login, drop, reconnect and list result.</CardDescription>
      </CardHeader>
      <CardContent className="px-0">
        {!rows && <ErrorState error={error} what="Could not read the connection log" onRetry={onRetry} className="mx-4 mb-3 w-auto" />}
        {rows && rows.length === 0 && <EmptyState title="No Market Data events today" hint="Logins, drops, reconnects and list downloads show here as they happen." />}
        {rows && rows.length > 0 && (
          <Table aria-label="Market Data connection log, today">
            <TableHeader>
              <TableRow className="hover:bg-transparent">
                <TableHead className="w-28 pl-4 text-muted-foreground">Time (IST)</TableHead>
                <TableHead className="w-56 text-muted-foreground">Event</TableHead>
                <TableHead className="pr-4 text-muted-foreground">Detail</TableHead>
              </TableRow>
            </TableHeader>
            <TableBody>
              {rows.map((r) => (
                <TableRow key={r.event_id} className="h-7">
                  <TableCell className="py-0 pl-4 font-mono">{fmtTime(r.at)}</TableCell>
                  <TableCell className="py-0">{logTitle(r.event)}</TableCell>
                  <TableCell className="py-0 pr-4 whitespace-normal text-muted-foreground">{r.detail}</TableCell>
                </TableRow>
              ))}
            </TableBody>
          </Table>
        )}
      </CardContent>
    </Card>
  )
}
