// The picked strategy's head and its alert rows (approved preview, right column): name, state and actions; the banner
// of a retired or DEMO strategy; "Alerts mapped to <name>" with one row per instrument (rule D3), the instruments its
// messages named without a row (rule C4) and the hints under them.
import { useState } from 'react'
import {
  ArchiveIcon,
  CirclePlusIcon,
  CircleXIcon,
  EllipsisVerticalIcon,
  FlaskConicalIcon,
  InfoIcon,
  KeyRoundIcon,
  ListChecksIcon,
  PencilIcon,
  RotateCcwIcon,
  Trash2Icon,
  TriangleAlertIcon,
  WebhookIcon,
} from 'lucide-react'
import { Alert, AlertDescription } from '@/components/ui/alert'
import { Button } from '@/components/ui/button'
import { Card, CardAction, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'
import { DropdownMenu, DropdownMenuContent, DropdownMenuGroup, DropdownMenuItem, DropdownMenuSeparator, DropdownMenuTrigger } from '@/components/ui/dropdown-menu'
import { Spinner } from '@/components/ui/spinner'
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from '@/components/ui/table'
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip'
import { StatusBadge } from '@/components/app/badges'
import { Lamp } from '@/components/app/lights'
import { WarningAlert } from '@/components/app/surfaces'
import { candlesLabel, dayAndMinute, quietHint, rowLamp, todayDetail, type LampContext } from '@/components/app/strategyWords'
import { sideWord } from '@/lib/engine/words'
import type { AlertRowView, LastMessageView, RunCard, StrategyView } from '@/lib/engine/types'
import { fmtHm, fmtInt, fmtShortDate, fmtTime, istDay } from '@/lib/format'
import { cn } from '@/lib/utils'

/** What the operator can do to a strategy and its rows; each opens a dialog or acts at once. */
export type StrategyActions = {
  edit: (s: StrategyView) => void
  newCode: (s: StrategyView) => void
  retire: (s: StrategyView) => void
  reuse: (s: StrategyView) => Promise<void>
  /** Add alert; `search` fills its search box (an instrument its messages named without a row) */
  addAlert: (s: StrategyView, search?: string) => void
  removeAlert: (s: StrategyView, row: AlertRowView) => void
  addScript: (s: StrategyView) => void
  viewScript: (s: StrategyView, scriptId: string) => void
  /** the engine puts the secret code on the clipboard */
  copySecret: (s: StrategyView) => void
  /** plain text onto the clipboard, with a toast naming it */
  copy: (text: string, what: string) => void
  /** Running strategies with this run picked */
  openRun: (runId: string) => void
}

/** Whether the operator may change it: not the DEMO strategy (rule A13), not retired (rule A11). */
export const isChangeable = (s: StrategyView) => !s.development && !s.retired_at

/** The side as sent, in the plan's words and its colour (Long green, Short red, Flat plain). */
export function SideWord({ side }: { side: string }) {
  const s = side.toLowerCase()
  return <span className={cn('font-medium', s === 'long' && 'text-success', s === 'short' && 'text-destructive')}>{sideWord(side)}</span>
}

export function DetailHead({ strategy, stale, actions }: { strategy: StrategyView; stale: boolean; actions: StrategyActions }) {
  const [busy, setBusy] = useState(false)
  const s = strategy
  const sub = s.development
    ? `${candlesLabel(s.candle_minutes)} · from the development settings · read-only`
    : s.retired_at
      ? `${candlesLabel(s.candle_minutes)} · retired ${dayAndMinute(s.retired_at)}`
      : `${candlesLabel(s.candle_minutes)} · added ${dayAndMinute(s.added_at)}`
  const reuse = async () => {
    setBusy(true)
    try {
      await actions.reuse(s)
    } finally {
      setBusy(false)
    }
  }
  return (
    <div className="flex items-start gap-3">
      <div className="min-w-0">
        <div className="flex flex-wrap items-center gap-2">
          <h2 className="text-xl leading-tight font-semibold">{s.name}</h2>
          {s.retired_at ? (
            <StatusBadge tone="neutral">Retired</StatusBadge>
          ) : s.development ? (
            <StatusBadge tone="warning">Development only</StatusBadge>
          ) : (
            <StatusBadge tone="success">Active</StatusBadge>
          )}
          {!s.development && <StatusBadge tone="neutral">Rules run in TradingView</StatusBadge>}
        </div>
        <p className="mt-0.5 text-muted-foreground">{sub}</p>
      </div>
      {!stale && !s.development && (
        <div className="ml-auto flex flex-none items-center gap-1.5">
          {s.retired_at ? (
            <Button variant="outline" disabled={busy} onClick={() => void reuse()}>
              {busy ? <Spinner data-icon="inline-start" /> : <RotateCcwIcon data-icon="inline-start" />}
              Use again
            </Button>
          ) : (
            <>
              <Button variant="outline" onClick={() => actions.edit(s)}>
                <PencilIcon data-icon="inline-start" />
                Edit
              </Button>
              <DropdownMenu>
                <Tooltip>
                  <TooltipTrigger render={<DropdownMenuTrigger render={<Button variant="ghost" size="icon" aria-label={`More for ${s.name}: new code, retire`} />} />}>
                    <EllipsisVerticalIcon />
                  </TooltipTrigger>
                  <TooltipContent>More: New code, Retire</TooltipContent>
                </Tooltip>
                <DropdownMenuContent align="end" className="w-44">
                  <DropdownMenuGroup>
                    <DropdownMenuItem onClick={() => actions.newCode(s)}>
                      <KeyRoundIcon />
                      New code
                    </DropdownMenuItem>
                  </DropdownMenuGroup>
                  <DropdownMenuSeparator />
                  <DropdownMenuGroup>
                    <DropdownMenuItem variant="destructive" onClick={() => actions.retire(s)}>
                      <ArchiveIcon />
                      Retire
                    </DropdownMenuItem>
                  </DropdownMenuGroup>
                </DropdownMenuContent>
              </DropdownMenu>
            </>
          )}
        </div>
      )}
    </div>
  )
}

/** A retired or DEMO strategy says what that means. */
export function StateBanner({ strategy }: { strategy: StrategyView }) {
  if (strategy.retired_at)
    return (
      <Alert>
        <ArchiveIcon />
        <AlertDescription>
          <span>
            <b className="font-semibold">Retired.</b> Its messages are rejected, like an unknown strategy’s. Its alerts, script copies and records stay. Use again brings it back
            with the same name and secret code.
          </span>
        </AlertDescription>
      </Alert>
    )
  if (strategy.development)
    return (
      <WarningAlert>
        <FlaskConicalIcon />
        <AlertDescription>
          <span>
            <b className="font-semibold">Development builds only.</b> Start-up makes DEMO from the development settings, so that just send-alert goes through the same checks
            as TradingView. The installed app never has it. It cannot be edited, retired or given a new code.
          </span>
        </AlertDescription>
      </WarningAlert>
    )
  return null
}

/** "11:23 candle, at 11:24:01"; another day's message says its day. */
function LastMessage({ last, today }: { last: LastMessageView; today: string }) {
  const day = istDay(last.received_at)
  return (
    <span className="flex flex-wrap items-center gap-x-1.5 gap-y-0.5">
      <SideWord side={last.side} />
      <span className="text-muted-foreground">
        {day !== today && `${fmtShortDate(day)} `}
        {fmtHm(last.candle_time)} candle, at
      </span>
      <span className="font-mono">{fmtTime(last.received_at)}</span>
      {last.from_this_pc && <span className="text-muted-foreground">from this PC</span>}
      {last.version_differs && last.script_version && <StatusBadge tone="warning">version {last.script_version}</StatusBadge>}
    </span>
  )
}

/** Under the instrument: its exchange and kind, and what the instrument list says about it (rule D2). */
function InstrumentCell({ row }: { row: AlertRowView }) {
  return (
    <span className="flex flex-col gap-0.5">
      <span className="flex flex-wrap items-center gap-x-1.5">
        <span className="font-medium">{row.instrument}</span>
        <span className="text-muted-foreground">
          {row.exchange}
          {row.kind && ` · ${row.kind}`}
        </span>
      </span>
      {row.listed === 'not_listed' ? (
        <span className="flex items-center gap-1 text-xs text-warning">
          <TriangleAlertIcon className="size-3" aria-hidden="true" />
          Not in the latest instrument list
        </span>
      ) : (
        !row.picked &&
        row.listed !== 'no_list' && <span className="text-xs text-muted-foreground">Not picked on Instruments: its option prices are not read yet</span>
      )}
    </span>
  )
}

function RowMenu({ strategy, row, actions, onSteps }: { strategy: StrategyView; row: AlertRowView; actions: StrategyActions; onSteps: () => void }) {
  return (
    <DropdownMenu>
      <Tooltip>
        <TooltipTrigger
          render={
            <DropdownMenuTrigger
              render={<Button variant="ghost" size="icon-sm" aria-label={`More for ${row.instrument}: TradingView steps, copy the secret code, copy the alert address, remove`} />}
            />
          }
        >
          <EllipsisVerticalIcon />
        </TooltipTrigger>
        <TooltipContent>More: TradingView steps, copy the secret code, copy the alert address, remove</TooltipContent>
      </Tooltip>
      <DropdownMenuContent align="end" className="w-56">
        <DropdownMenuGroup>
          <DropdownMenuItem onClick={onSteps}>
            <ListChecksIcon />
            TradingView steps
          </DropdownMenuItem>
          <DropdownMenuItem disabled={strategy.secret.state !== 'kept'} onClick={() => actions.copySecret(strategy)}>
            <KeyRoundIcon />
            Copy secret code
          </DropdownMenuItem>
          <DropdownMenuItem disabled title="The alert address comes with the TradingView alerts screen">
            <WebhookIcon />
            Copy alert address
          </DropdownMenuItem>
        </DropdownMenuGroup>
        <DropdownMenuSeparator />
        <DropdownMenuGroup>
          <DropdownMenuItem variant="destructive" onClick={() => actions.removeAlert(strategy, row)}>
            <Trash2Icon />
            Remove
          </DropdownMenuItem>
        </DropdownMenuGroup>
      </DropdownMenuContent>
    </DropdownMenu>
  )
}

/** The strategy runs an alert row's messages reach (ALG-7 PICK 16; brief ALG-8): each opens on Running strategies. */
function RowRuns({ runs, onOpen }: { runs?: RunCard[]; onOpen: (runId: string) => void }) {
  if (!runs) return null
  if (runs.length === 0) return <span className="text-muted-foreground">None</span>
  return (
    <span className="flex flex-col items-start">
      {runs.map((run) => (
        <Button key={run.run_id} variant="link" size="xs" className="h-auto px-0 text-xs/relaxed" onClick={() => onOpen(run.run_id)}>
          {run.label}
        </Button>
      ))}
    </span>
  )
}

export function AlertsCard({
  strategy,
  ctx,
  today,
  runs,
  actions,
  onSteps,
}: {
  strategy: StrategyView
  ctx: LampContext
  today: string
  /** the strategy runs, to show the ones each row reaches; undefined until they have loaded */
  runs?: RunCard[]
  actions: StrategyActions
  /** "TradingView steps" for a row: the steps card shows that instrument */
  onSteps: (row: AlertRowView) => void
}) {
  const s = strategy
  const changeable = isChangeable(s) && !ctx.stale
  const quiet = s.rows.map((r) => quietHint(s, r)).filter((h): h is string => h !== null)
  const notMapped = s.not_mapped
  return (
    <Card className={cn('gap-3', s.retired_at && 'opacity-60')}>
      <CardHeader>
        <CardTitle>Alerts mapped to {s.name}</CardTitle>
        <CardDescription>One TradingView alert per instrument serves every run of {s.name} on it. Times IST; counts since midnight.</CardDescription>
        {changeable && (
          <CardAction>
            <Button size="sm" variant="outline" onClick={() => actions.addAlert(s)}>
              <CirclePlusIcon data-icon="inline-start" />
              Add alert
            </Button>
          </CardAction>
        )}
      </CardHeader>
      <CardContent className="px-0">
        {s.rows.length === 0 && notMapped.length === 0 ? (
          <p className="px-4 pb-1 text-muted-foreground">
            No alert yet. {changeable ? 'Add one for each instrument whose chart runs the script; its messages for any other instrument are rejected.' : 'Its messages are rejected.'}
          </p>
        ) : (
          <Table aria-label={`Alerts mapped to ${s.name}`} className={cn(ctx.stale && '[&_tbody]:opacity-60')}>
            <TableHeader>
              <TableRow>
                <TableHead className="pl-4">Instrument</TableHead>
                <TableHead>Name in messages</TableHead>
                <TableHead>Last accepted message</TableHead>
                <TableHead>Today</TableHead>
                <TableHead>On time</TableHead>
                <TableHead>Runs</TableHead>
                <TableHead className="pr-4 text-right">
                  <span className="sr-only">Actions</span>
                </TableHead>
              </TableRow>
            </TableHeader>
            <TableBody>
              {s.rows.map((row) => (
                <TableRow key={row.alert_row_id}>
                  <TableCell className="pl-4 align-top">
                    <InstrumentCell row={row} />
                  </TableCell>
                  <TableCell className="align-top font-mono">{row.name_in_messages}</TableCell>
                  <TableCell className="align-top whitespace-normal">
                    {row.last ? <LastMessage last={row.last} today={today} /> : <span className="text-muted-foreground">No message yet</span>}
                  </TableCell>
                  <TableCell className="align-top">
                    {row.accepted_today === 0 && row.not_followed_today === 0 ? (
                      <span className="text-muted-foreground">None</span>
                    ) : (
                      <Tooltip>
                        <TooltipTrigger render={<span />}>
                          <span className="font-mono">{fmtInt(row.accepted_today)}</span> accepted
                          {row.not_followed_today > 0 && <span className="text-muted-foreground"> · {fmtInt(row.not_followed_today)} not followed</span>}
                          <span className="sr-only">: {todayDetail(row)}</span>
                        </TooltipTrigger>
                        <TooltipContent className="max-w-96">{todayDetail(row)}</TooltipContent>
                      </Tooltip>
                    )}
                  </TableCell>
                  <TableCell className="align-top">
                    <Lamp {...rowLamp(s, row, ctx)} />
                  </TableCell>
                  <TableCell className="align-top whitespace-normal">
                    <RowRuns runs={runs?.filter((run) => run.alert_row_id === row.alert_row_id && run.status !== 'stopped')} onOpen={actions.openRun} />
                  </TableCell>
                  <TableCell className="pr-4 text-right align-top">{changeable && <RowMenu strategy={s} row={row} actions={actions} onSteps={() => onSteps(row)} />}</TableCell>
                </TableRow>
              ))}
              {notMapped.map((n) => (
                <TableRow key={`not-mapped-${n.instrument}`} className="bg-destructive/5 hover:bg-destructive/8">
                  <TableCell className="pl-4 align-top">
                    <span className="flex flex-wrap items-center gap-x-1.5">
                      <span className="font-medium">{n.instrument}</span>
                      <span className="text-muted-foreground">no alert</span>
                    </span>
                  </TableCell>
                  <TableCell className="align-top font-mono">{n.instrument}</TableCell>
                  <TableCell className="align-top">
                    <span className="flex items-center gap-1 text-destructive">
                      <CircleXIcon className="size-3.5" aria-hidden="true" />
                      Rejected: not mapped
                    </span>
                  </TableCell>
                  <TableCell className="align-top">
                    <span className="font-mono">{fmtInt(n.count)}</span> rejected <span className="text-muted-foreground">· last {fmtTime(n.last_at)}</span>
                  </TableCell>
                  <TableCell className="align-top">
                    <Lamp tone="bad" word="Not followed" title={`${s.name} has no alert for ${n.instrument}`} />
                  </TableCell>
                  <TableCell />
                  <TableCell className="pr-4 text-right align-top">
                    {changeable && (
                      <Button size="sm" variant="outline" onClick={() => actions.addAlert(s, n.instrument)}>
                        <CirclePlusIcon data-icon="inline-start" />
                        Add alert
                      </Button>
                    )}
                  </TableCell>
                </TableRow>
              ))}
            </TableBody>
          </Table>
        )}
        {!ctx.stale &&
          quiet.map((hint) => (
            <p key={hint} className="flex items-start gap-1.5 px-4 pt-2.5 text-warning">
              <TriangleAlertIcon className="mt-0.5 size-3.5 flex-none" aria-hidden="true" />
              {hint}
            </p>
          ))}
        {notMapped.length > 0 && changeable && (
          <p className="flex items-start gap-1.5 px-4 pt-2.5 text-muted-foreground">
            <InfoIcon className="mt-0.5 size-3.5 flex-none" aria-hidden="true" />
            Messages for an instrument without an alert are rejected and not followed. Add the alert if {s.name} should follow {notMapped.map((n) => n.instrument).join(' or ')};
            otherwise delete that alert in TradingView.
          </p>
        )}
      </CardContent>
    </Card>
  )
}
