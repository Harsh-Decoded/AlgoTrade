// "About this copy": the version, build, mode, database, alert receiver and file places to copy with a trace id when
// reporting a problem. Shown in the status bar's (i) popover, or as a dialog while the status bar is hidden.
import { useState } from 'react'
import { CheckIcon, CopyIcon } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { Dialog, DialogContent, DialogDescription, DialogHeader, DialogTitle } from '@/components/ui/dialog'
import { Wrap } from '@/components/app/text'
import { brand } from '@/lib/brand'
import { copyText } from '@/lib/clipboard'
import { useAppState } from '@/lib/engine/app'
import type { AppState } from '@/lib/engine/types'
import { fmtDateTime } from '@/lib/format'
import { shell, useShell } from '@/lib/shellState'
import { cn } from '@/lib/utils'

export const ABOUT_NOTE = 'Copy these details with the trace id when you report a problem.'

type Row = { label: string; value: string; mono?: boolean }

/** The rows, in the order shown and copied. Before the engine runs only the build is known. */
export function aboutRows(app: AppState): Row[] {
  const v = app.version
  const rows: Row[] = [
    { label: 'Version', value: v.environment === 'dev' ? `${v.version}, development build` : v.version },
    { label: 'Commit', value: v.commit, mono: true },
    { label: 'Built', value: fmtDateTime(v.built_at) },
  ]
  if (app.state !== 'running') return rows
  const a = app.about
  return [
    ...rows,
    { label: 'Trading mode', value: a.mode.toUpperCase() },
    { label: 'Database', value: a.database, mono: true },
    { label: 'Alert receiver', value: a.alert_receiver, mono: true },
    { label: 'Settings file', value: a.settings_file, mono: true },
    { label: 'Log folder', value: a.log_folder, mono: true },
  ]
}

export function AboutDetails() {
  const app = useAppState()
  const [copied, setCopied] = useState(false)
  if (!app) return null
  const rows = aboutRows(app)
  const copy = () => {
    if (copyText([brand.product, ...rows.map((r) => `${r.label}: ${r.value}`)].join('\n'))) {
      setCopied(true)
      setTimeout(() => setCopied(false), 2000)
    }
  }
  return (
    <div className="flex flex-col gap-3">
      <dl className="grid grid-cols-[auto_minmax(0,1fr)] gap-x-4 gap-y-1">
        {rows.map((r) => (
          <div key={r.label} className="contents">
            <dt className="text-muted-foreground">{r.label}</dt>
            <dd className={cn('m-0', r.mono && 'font-mono')}>
              <Wrap>{r.value}</Wrap>
            </dd>
          </div>
        ))}
      </dl>
      <div className="flex justify-end">
        <Button size="sm" variant="outline" onClick={copy}>
          {copied ? <CheckIcon data-icon="inline-start" /> : <CopyIcon data-icon="inline-start" />}
          {copied ? 'Copied' : 'Copy details'}
        </Button>
      </div>
    </div>
  )
}

/** About while the status bar (and its popover) is hidden. */
export function AboutDialog() {
  const { overlay } = useShell()
  return (
    <Dialog open={overlay === 'about'} onOpenChange={(o) => (o ? shell.open('about') : shell.close())}>
      <DialogContent className="sm:max-w-lg">
        <DialogHeader>
          <DialogTitle>About this copy</DialogTitle>
          <DialogDescription>{ABOUT_NOTE}</DialogDescription>
        </DialogHeader>
        <AboutDetails />
      </DialogContent>
    </Dialog>
  )
}
