// The picked strategy's cards under its alerts (approved preview): "In TradingView" (the steps for one instrument, with
// Copy for each of the script's three settings, and the message format), "Settings <product> uses" (rules A4-A10, E4),
// "Script copies (record only)" (rule E3) and "History" from the audit log (rule A12). The secret code is never shown:
// dots, and Copy asks the engine to put it on the clipboard.
import { CopyIcon, EyeIcon, FileCodeIcon, HistoryIcon, InfoIcon, KeyRoundIcon, TriangleAlertIcon } from 'lucide-react'
import { Alert, AlertDescription } from '@/components/ui/alert'
import { Button } from '@/components/ui/button'
import { Card, CardAction, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'
import { Empty, EmptyContent, EmptyDescription, EmptyHeader, EmptyMedia, EmptyTitle } from '@/components/ui/empty'
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from '@/components/ui/table'
import { StatusBadge } from '@/components/app/badges'
import { KeyValues, type KeyValue } from '@/components/app/data'
import {
  candleWords,
  durationWords,
  firstMessageWords,
  historyTone,
  lastCandleWords,
  lateWords,
  missingSidesWords,
  sampleMessage,
  sidesWords,
  valuesLine,
} from '@/components/app/strategyWords'
import { brand } from '@/lib/brand'
import type { AlertRowView, StrategiesView, StrategyView } from '@/lib/engine/types'
import { hostPort } from '@/lib/engine/words'
import { fmtClock, fmtShortDate, fmtTime, istDay } from '@/lib/format'
import { cn } from '@/lib/utils'
import { workspace } from '@/workspace/controller'
import { isChangeable, type StrategyActions } from './detail'

/** Sixteen dots: the secret code is never on the screen (rule A10). */
const DOTS = '••••••••••••••••'

/** A value with its Copy button, as a read-only field. */
function CopyField({ value, label, onCopy, disabled }: { value: string; label: string; onCopy: () => void; disabled?: boolean }) {
  return (
    <span className="flex h-7 min-w-0 items-center gap-1.5 rounded-md border bg-card pr-0.5 pl-2.5">
      <span className="min-w-0 flex-1 truncate font-mono">{value}</span>
      <Button size="sm" variant="ghost" aria-label={`Copy ${label}`} disabled={disabled} onClick={onCopy}>
        <CopyIcon data-icon="inline-start" />
        Copy
      </Button>
    </span>
  )
}

/** "Mon 14 Dec 16:35" (a table headed with IST). */
const dayMinute = (at: string) => `${fmtShortDate(istDay(at))} ${fmtTime(at).slice(0, 5)}`
/** "Mon 14 Dec 16:35:40". */
const daySecond = (at: string) => `${fmtShortDate(istDay(at))} ${fmtTime(at)}`

/** Where the code is kept, in words. */
const keptWords = (keyStore: StrategiesView['key_store']) =>
  keyStore === 'memory' ? 'in memory only (development setting): gone when the app closes' : 'in this computer’s key store'

/** The alert address for step 3: its URL once saved, and whether TradingView can send to it yet. */
export type StepAddress = { url: string; working: boolean }

export function TradingViewCard({
  strategy,
  row,
  view,
  address,
  today,
  actions,
}: {
  strategy: StrategyView
  /** the instrument the steps are for; null before any alert row */
  row: AlertRowView | null
  view: Pick<StrategiesView, 'receiver' | 'market_open' | 'next_open'>
  /** null until an alert address is saved (brief ALG-7 part 7b) */
  address: StepAddress | null
  today: string
  actions: StrategyActions
}) {
  const s = strategy
  const instrument = row?.name_in_messages ?? 'NIFTY'
  const chart = row ? `${row.exchange}:${row.name_in_messages}` : 'NSE:NIFTY'
  const noMessageYet = s.rows.length > 0 && s.rows.every((r) => !r.last)
  return (
    <Card className="gap-3">
      <CardHeader>
        <CardTitle>In TradingView</CardTitle>
        <CardDescription>Once per instrument. TradingView keeps the script’s settings inside each alert: after a new secret code, make the alerts again.</CardDescription>
      </CardHeader>
      <CardContent className="flex flex-col gap-3">
        {noMessageYet && !view.market_open && (
          <Alert>
            <InfoIcon />
            <AlertDescription>
              <span>
                <b className="font-semibold">Next, in TradingView.</b> {firstMessageWords(s.candle_minutes, view.next_open, today)}.
              </span>
            </AlertDescription>
          </Alert>
        )}
        <ol className="flex list-decimal flex-col gap-2.5 pl-4.5 marker:text-muted-foreground">
          <li>
            Open {row ? `${row.instrument}’s` : 'the instrument’s'} own chart (<span className="font-mono">{chart}</span>) with {s.candle_minutes}-minute candles.
          </li>
          <li>
            Add the {s.name} script and type its three settings:
            <span className="mt-2 mb-0.5 grid grid-cols-[max-content_minmax(0,1fr)] items-center gap-x-2.5 gap-y-1.5">
              <span className="text-muted-foreground">Strategy name</span>
              <CopyField value={s.name} label="the strategy name" onCopy={() => actions.copy(s.name, 'Strategy name')} />
              <span className="text-muted-foreground">Instrument name</span>
              <CopyField value={instrument} label="the instrument name" onCopy={() => actions.copy(instrument, 'Instrument name')} />
              <span className="text-muted-foreground">Secret code</span>
              <CopyField value={DOTS} label="the secret code" disabled={s.secret.state !== 'kept'} onCopy={() => actions.copySecret(s)} />
            </span>
          </li>
          <li>
            Make one alert on that chart: condition “{s.name}”, then “Any alert() function call”. In its notifications turn on Webhook URL and paste the alert address
            {address ? ':' : '.'}
            {address && (
              <span className="mt-1.5 block">
                <CopyField value={address.url} label="the alert address" onCopy={() => actions.copy(address.url, 'Alert address')} />
              </span>
            )}
            {(!address || !address.working) && (
              <span className="mt-1.5 flex items-start gap-1.5 text-muted-foreground">
                <InfoIcon className="mt-0.5 size-3.5 flex-none" aria-hidden="true" />
                <span>
                  {address
                    ? 'TradingView can send to it once its certificate is in place: see '
                    : `No alert address yet. Until it is set up, only this PC can send messages, to ${hostPort(view.receiver)}. Set it up on `}
                  <Button variant="link" size="xs" className="h-auto px-0 text-xs/relaxed" onClick={() => workspace.open('/tradingview')}>
                    TradingView alerts
                  </Button>
                  .
                </span>
              </span>
            )}
          </li>
          <li>Each message names the script’s version (script_version). Keep it the same as the newest script copy below.</li>
        </ol>
        <div className="font-medium">
          Message format{' '}
          <span className="font-normal text-muted-foreground">· the script builds it at every finished candle; full format for the script author in docs/alerts/ALERT_MESSAGE.txt</span>
        </div>
        <pre className="rounded-lg bg-muted px-3 py-2.5 font-mono text-xs/relaxed break-words whitespace-pre-wrap">{sampleMessage(s, instrument, today)}</pre>
      </CardContent>
    </Card>
  )
}

function SecretValue({ strategy, keyStore, stale, actions }: { strategy: StrategyView; keyStore: StrategiesView['key_store']; stale: boolean; actions: StrategyActions }) {
  const s = strategy
  if (s.secret.state === 'development') return <span className="text-muted-foreground">From the development settings (APP_DEMO_SECRET)</span>
  if (s.retired_at)
    return s.secret.state === 'kept' ? (
      <span className="text-muted-foreground">Kept {keptWords(keyStore)} for Use again</span>
    ) : (
      <span className="text-muted-foreground">Not in this computer’s key store: New code makes one after Use again</span>
    )
  switch (s.secret.state) {
    case 'kept':
      return (
        <>
          <span className="font-mono">{DOTS}</span>
          <Button size="sm" variant="outline" onClick={() => actions.copySecret(s)}>
            <CopyIcon data-icon="inline-start" />
            Copy
          </Button>
          {!stale && (
            <Button size="sm" variant="outline" onClick={() => actions.newCode(s)}>
              <KeyRoundIcon data-icon="inline-start" />
              New code
            </Button>
          )}
          <span className="text-muted-foreground">{keptWords(keyStore)}</span>
        </>
      )
    case 'missing':
      return (
        <>
          <span className="flex items-center gap-1 text-destructive">
            <TriangleAlertIcon className="size-3.5" aria-hidden="true" />
            Not in this computer’s key store: its messages are rejected
          </span>
          {!stale && (
            <Button size="sm" variant="outline" onClick={() => actions.newCode(s)}>
              <KeyRoundIcon data-icon="inline-start" />
              New code
            </Button>
          )}
        </>
      )
    case 'unreadable':
      return (
        <span className="flex items-center gap-1 text-destructive">
          <TriangleAlertIcon className="size-3.5" aria-hidden="true" />
          The key store cannot be read ({s.secret.problem}): its messages are rejected
        </span>
      )
  }
}

export function SettingsCard({ strategy, keyStore, stale, actions }: { strategy: StrategyView; keyStore: StrategiesView['key_store']; stale: boolean; actions: StrategyActions }) {
  const s = strategy
  const missing = missingSidesWords(s.sides)
  const version = s.message_version
  const newest = s.copies[0]
  const rows: KeyValue[] = [
    {
      name: 'Candle length',
      value: (
        <>
          <span>{candleWords(s.candle_minutes)}</span>
          <span className="text-muted-foreground">from 09:15 IST, named by their start</span>
        </>
      ),
    },
    {
      name: 'Candles a day',
      value: (
        <>
          <span>
            <span className="font-mono">{s.messages_per_day}</span>, 09:15 to {s.last_candle}
          </span>
          <span className="text-muted-foreground">{lastCandleWords(s)}</span>
        </>
      ),
    },
    {
      name: 'Sides it sends',
      value: (
        <>
          <span>{sidesWords(s.sides)}</span>
          {missing && <span className="text-muted-foreground">{missing}</span>}
        </>
      ),
    },
    {
      name: 'Missing-signal times',
      value: (
        <>
          <span>
            alert after {durationWords(s.alert_after_secs)}, square off after {durationWords(s.square_off_after_secs)}
          </span>
          <span className="text-muted-foreground">defaults for new runs; each run can change its own</span>
        </>
      ),
    },
    { name: 'A message is late', value: lateWords(s.candle_minutes) },
    { name: 'Secret code', value: <SecretValue strategy={s} keyStore={keyStore} stale={stale} actions={actions} /> },
  ]
  if (isChangeable(s) && version)
    rows.push({
      name: 'Script version in messages',
      value: (
        <>
          <span className="font-mono">{version.version}</span>
          {version.matches_newest_copy ? (
            <StatusBadge tone="success">the newest copy</StatusBadge>
          ) : (
            <StatusBadge tone="warning">{newest ? `not the newest copy, ${newest.version}` : 'no script copy yet'}</StatusBadge>
          )}
        </>
      ),
    })
  rows.push({
    name: 'Where the rules run',
    value: s.development ? (
      <span className="text-muted-foreground">Nowhere: messages come from just send-alert on this PC</span>
    ) : (
      <>
        TradingView<span className="text-muted-foreground">built into {brand.product}: a later phase</span>
      </>
    ),
  })
  return (
    <Card className={cn('gap-3', s.retired_at && 'opacity-60')}>
      <CardHeader>
        <CardTitle>Settings {brand.product} uses</CardTitle>
        <CardDescription>The rules stay in the script; {brand.product} keeps only these.</CardDescription>
      </CardHeader>
      <KeyValues rows={rows} />
    </Card>
  )
}

export function ScriptsCard({ strategy, stale, actions }: { strategy: StrategyView; stale: boolean; actions: StrategyActions }) {
  const s = strategy
  const canAdd = isChangeable(s) && !stale
  if (s.development)
    return (
      <Card className="gap-3">
        <CardHeader>
          <CardTitle>Script copies (record only)</CardTitle>
        </CardHeader>
        <Empty className="py-4">
          <EmptyHeader>
            <EmptyMedia variant="icon">
              <FileCodeIcon />
            </EmptyMedia>
            <EmptyDescription>DEMO has no script: its messages come from just send-alert.</EmptyDescription>
          </EmptyHeader>
        </Empty>
      </Card>
    )
  const version = s.message_version
  const differs = isChangeable(s) && version && !version.matches_newest_copy
  return (
    <Card className={cn('gap-3', s.retired_at && 'opacity-60')}>
      <CardHeader>
        <CardTitle>Script copies (record only)</CardTitle>
        <CardDescription>
          {s.copies.length ? 'Dated copies of the script and the values it runs with; never changed, never traded on.' : `Dated copies of the ${s.name} script and the values it runs with.`}
        </CardDescription>
        {canAdd && s.copies.length > 0 && (
          <CardAction>
            <Button size="sm" variant="outline" onClick={() => actions.addScript(s)}>
              <FileCodeIcon data-icon="inline-start" />
              Add script copy
            </Button>
          </CardAction>
        )}
      </CardHeader>
      <CardContent className="px-0">
        {s.copies.length === 0 ? (
          <Empty className="py-4">
            <EmptyHeader>
              <EmptyMedia variant="icon">
                <FileCodeIcon />
              </EmptyMedia>
              <EmptyTitle>No copy yet</EmptyTitle>
              <EmptyDescription>Keep a dated copy of the script as it runs in TradingView. {brand.product} never runs or trades on it.</EmptyDescription>
            </EmptyHeader>
            {canAdd && (
              <EmptyContent>
                <Button size="sm" variant="outline" onClick={() => actions.addScript(s)}>
                  <FileCodeIcon data-icon="inline-start" />
                  Add script copy
                </Button>
              </EmptyContent>
            )}
          </Empty>
        ) : (
          <Table aria-label={`${s.name} script copies`}>
            <TableHeader>
              <TableRow>
                <TableHead className="pl-4">Saved (IST)</TableHead>
                <TableHead>Version</TableHead>
                <TableHead>Values</TableHead>
                <TableHead>
                  <span className="sr-only">In use</span>
                </TableHead>
                <TableHead className="pr-4 text-right">
                  <span className="sr-only">View</span>
                </TableHead>
              </TableRow>
            </TableHeader>
            <TableBody>
              {s.copies.map((copy, i) => (
                <TableRow key={copy.script_id}>
                  <TableCell className="w-30 pl-4 font-mono" title={fmtClock(copy.added_at)}>
                    {dayMinute(copy.added_at)}
                  </TableCell>
                  <TableCell className="font-mono">{copy.version}</TableCell>
                  <TableCell className="max-w-0 w-full truncate text-muted-foreground" title={copy.values.map((v) => `${v.name}: ${v.value}`).join('; ')}>
                    {valuesLine(copy.values)}
                  </TableCell>
                  <TableCell>{i === 0 && <StatusBadge tone="success">In use</StatusBadge>}</TableCell>
                  <TableCell className="pr-4 text-right">
                    <Button size="sm" variant="ghost" aria-label={`View script copy ${copy.version}`} onClick={() => actions.viewScript(s, copy.script_id)}>
                      <EyeIcon data-icon="inline-start" />
                      View
                    </Button>
                  </TableCell>
                </TableRow>
              ))}
            </TableBody>
          </Table>
        )}
        {differs && version && (
          <p className="flex items-start gap-1.5 px-4 pt-2.5 text-warning">
            <TriangleAlertIcon className="mt-0.5 size-3.5 flex-none" aria-hidden="true" />
            Messages since {fmtTime(version.since)} carry version {version.version}, which has no copy here. Add a copy of the new script; trading goes on.
          </p>
        )}
      </CardContent>
    </Card>
  )
}

export function HistoryCard({ strategy }: { strategy: StrategyView }) {
  const rows = strategy.history
  return (
    <Card className="gap-3">
      <CardHeader>
        <CardTitle>History</CardTitle>
        <CardDescription>From the audit log, newest first (times IST). Never the secret code.</CardDescription>
      </CardHeader>
      <CardContent className="px-0">
        {rows.length === 0 ? (
          <Empty className="py-4">
            <EmptyHeader>
              <EmptyMedia variant="icon">
                <HistoryIcon />
              </EmptyMedia>
              <EmptyDescription>Nothing yet.</EmptyDescription>
            </EmptyHeader>
          </Empty>
        ) : (
          <Table aria-label={`${strategy.name} history`}>
            <TableBody>
              {rows.map((r) => (
                <TableRow key={r.audit_id}>
                  <TableCell className="w-34 pl-4 font-mono" title={fmtClock(r.at)}>
                    {daySecond(r.at)}
                  </TableCell>
                  <TableCell className="w-34">
                    <StatusBadge tone={historyTone(r)}>{r.what}</StatusBadge>
                  </TableCell>
                  <TableCell className="max-w-0 w-full truncate pr-4 text-muted-foreground" title={r.detail}>
                    {r.detail}
                  </TableCell>
                </TableRow>
              ))}
            </TableBody>
          </Table>
        )}
      </CardContent>
    </Card>
  )
}
