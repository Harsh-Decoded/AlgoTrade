// The start-up check screen (decision 0023, pick 1): when a check fails the window stays open and says which check,
// why, and what to do, with Retry, Open log folder, Quit and the trace id. Nothing is traded and no alert is received
// until every check passes.
import { useState } from 'react'
import { CheckIcon, CircleCheckIcon, CircleDashedIcon, CircleXIcon, CopyIcon, FolderOpenIcon, RotateCwIcon } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardFooter, CardHeader } from '@/components/ui/card'
import { Spinner } from '@/components/ui/spinner'
import { ModeBadge } from '@/components/app/badges'
import { BrandMark } from '@/components/app/brand'
import { Note, Wrap } from '@/components/app/text'
import { brand } from '@/lib/brand'
import { copyText } from '@/lib/clipboard'
import { app } from '@/lib/engine/app'
import { engine } from '@/lib/engine/api'
import type { Check, CheckName, StartupReport } from '@/lib/engine/types'
import { toast } from '@/lib/toast'
import { cn } from '@/lib/utils'
import { quitApp } from './commands'

const CHECK_NAME: Record<CheckName, string> = {
  settings: 'Settings',
  log_folder: 'Log folder',
  database: 'Database',
  alert_receiver: 'Alert receiver',
}

const STATE_ICON = { passed: CircleCheckIcon, failed: CircleXIcon, skipped: CircleDashedIcon } as const
const STATE_WORD = { passed: 'passed', failed: 'failed', skipped: 'not checked' } as const
const STATE_COLOUR = { passed: 'text-success', failed: 'text-destructive', skipped: 'text-muted-foreground' } as const

function CheckRow({ check }: { check: Check }) {
  const Icon = STATE_ICON[check.state]
  return (
    <li className={cn('grid grid-cols-[auto_8rem_minmax(0,1fr)] items-start gap-2 px-3 py-2', check.state === 'failed' && 'bg-destructive/10')}>
      <Icon className={cn('mt-0.5 size-4', STATE_COLOUR[check.state])} aria-hidden="true" />
      <span className="font-medium">
        {CHECK_NAME[check.name]}
        <span className="sr-only">: {STATE_WORD[check.state]}.</span>
      </span>
      {/* a passed check names what it checked (a path, a server): a fact in the figures face */}
      <span
        className={cn(
          check.state === 'passed' && 'font-mono',
          check.state === 'failed' && 'text-destructive',
          check.state === 'skipped' && 'text-muted-foreground',
        )}
      >
        <Wrap>{check.detail}</Wrap>
      </span>
    </li>
  )
}

export function StartupScreen({ report, retrying }: { report: StartupReport; retrying: boolean }) {
  const [copied, setCopied] = useState(false)
  const copyTrace = () => {
    if (copyText(report.trace_id)) {
      setCopied(true)
      setTimeout(() => setCopied(false), 2000)
    }
  }
  const retry = () =>
    app.retry().catch((e: unknown) => toast.push({ tone: 'bad', title: 'Could not retry', body: e instanceof Error ? e.message : String(e) }))
  const openLogs = () =>
    engine.openLogFolder().catch((e: unknown) => toast.push({ tone: 'bad', title: 'Could not open the log folder', body: e instanceof Error ? e.message : String(e) }))
  return (
    <main className="flex h-svh items-center justify-center overflow-auto bg-sidebar p-6">
      <Card className="w-full max-w-xl shadow-lg">
        <CardHeader className="flex items-center gap-2">
          <BrandMark className="size-8" />
          <span className="text-sm font-medium">{brand.product}</span>
          <ModeBadge mode="paper" size="sm" className="ml-auto" />
        </CardHeader>
        <CardContent className="flex flex-col gap-4">
          <div>
            <h1 className="text-lg font-semibold">{brand.product} could not start</h1>
            <Note>A startup check failed. Nothing is traded and no alert is received until every check passes.</Note>
          </div>
          <ul aria-label="Start-up checks" className="flex flex-col divide-y overflow-hidden rounded-lg border">
            {report.checks.map((c) => (
              <CheckRow key={c.name} check={c} />
            ))}
          </ul>
          <dl className="grid grid-cols-[8rem_minmax(0,1fr)] gap-x-2 gap-y-1">
            <dt className="text-muted-foreground">Log file</dt>
            <dd className="m-0 font-mono">
              <Wrap>{report.log_file ?? 'none: the log folder could not be used'}</Wrap>
            </dd>
            <dt className="text-muted-foreground">Trace id</dt>
            <dd className="m-0 flex items-center gap-1.5 font-mono">
              <Wrap>{report.trace_id}</Wrap>
              <Button size="icon-xs" variant="ghost" aria-label={copied ? 'Trace id copied' : 'Copy the trace id'} onClick={copyTrace}>
                {copied ? <CheckIcon /> : <CopyIcon />}
              </Button>
            </dd>
          </dl>
        </CardContent>
        <CardFooter className="flex gap-2">
          <Button onClick={retry} disabled={retrying}>
            {retrying ? <Spinner data-icon="inline-start" /> : <RotateCwIcon data-icon="inline-start" />}
            {retrying ? 'Checking' : 'Retry'}
          </Button>
          <Button variant="outline" onClick={openLogs}>
            <FolderOpenIcon data-icon="inline-start" />
            Open log folder
          </Button>
          <Button variant="ghost" className="ml-auto" onClick={quitApp}>
            Quit
          </Button>
        </CardFooter>
      </Card>
    </main>
  )
}
