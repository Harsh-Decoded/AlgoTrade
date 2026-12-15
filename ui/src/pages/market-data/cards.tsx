// The Market Data page's cards (approved preview, state Connected and its variants): the connection, the stream and
// today's instrument list side by side, and the connection log. The stream's last tick, last candle, update count
// and clock check, and the spot and option price cards, come with live prices (brief ALG-5 part 5c).
import type { ReactNode } from 'react'
import { LockIcon } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from '@/components/ui/table'
import { StatusBadge } from '@/components/app/badges'
import { KeyValues, Meter, type KeyValue } from '@/components/app/data'
import { EmptyState, ErrorState } from '@/components/app/states'
import { connectionBadge, listBadge, logTitle, streamBadge } from '@/components/app/marketWords'
import type { LogRow, MarketDataStatus } from '@/lib/engine/types'
import { fmtBytes, fmtDate, fmtDayTime, fmtInt, fmtLongDate, fmtShortDate, fmtTime } from '@/lib/format'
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
          { name: 'Server', value: <span className="font-mono break-all">{md.server ?? '—'}</span> },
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

/** "308 in use, up to 442 of 1,000" with its meter; the limit is known once XTS has answered a subscription. */
function SubscriptionWords({ md }: { md: Pick<MarketDataStatus, 'subscriptions'> }) {
  const s = md.subscriptions
  return (
    <>
      <span className="font-mono">{fmtInt(s.in_use)}</span> in use, up to <span className="font-mono">{fmtInt(s.busiest)}</span>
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

export function StreamCard({ md }: { md: MarketDataStatus }) {
  const status = streamBadge(md.stream)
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
          { name: 'Subscriptions', value: <SubscriptionWords md={md} /> },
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
