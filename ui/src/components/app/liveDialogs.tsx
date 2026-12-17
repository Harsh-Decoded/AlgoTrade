// The Live switch's dialogs (brief ALG-9 A1 to A3; approved preview live-trading/switch, its Turn on and Turn off
// chips). Turn on shows what each client account still needs for a run on it to go live, then asks for LIVE typed: the
// switch turns on whatever the checks show, because by itself it sends no order (PICK 93). Turn off asks once, with no
// typing, and only while no run is Live (A3, PICK 94); otherwise it names the live runs and offers Running strategies.
import { useState } from 'react'
import { ArrowUpRightIcon, CheckIcon, CircleXIcon, ToggleLeftIcon, ToggleRightIcon } from 'lucide-react'
import { AlertDescription } from '@/components/ui/alert'
import { Button } from '@/components/ui/button'
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog'
import { Field, FieldLabel } from '@/components/ui/field'
import { Input } from '@/components/ui/input'
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from '@/components/ui/table'
import type { RunCard } from '@/lib/engine/types'
import { AskDialog } from './ask'
import { ModeBadge } from './badges'
import { Lamp } from './lights'
import { accountNeeds, type CheckCell, type LiveChecks } from './liveWords'
import { RunsList } from './runsList'
import { DangerAlert } from './surfaces'

/** The word that turns live trading on (A1): typed exactly, in capitals. */
export const LIVE_WORD = 'LIVE'

function Cell({ cell, span }: { cell: CheckCell; span?: number }) {
  return (
    <TableCell colSpan={span} className="align-top whitespace-normal">
      <Lamp tone={cell.tone} word={cell.words} title={cell.words} className="whitespace-normal" />
    </TableCell>
  )
}

/** "A run can go live only on an account whose checks all pass: CLIENT-07’s runs stay PAPER until it is logged in…" */
function ChecksNote({ checks }: { checks: LiveChecks }) {
  const waiting = checks.accounts.map((a) => ({ name: a.name, needs: accountNeeds(a) })).filter((a) => a.needs !== null)
  if (!checks.market.ready)
    return <p>No run can go live until Market Data is connected with today’s list; New strategy run and Modify check it again for each run.</p>
  if (checks.accounts.length === 0) return <p>No client account is linked yet: a run goes live only on a linked account whose checks all pass.</p>
  if (waiting.length === 0) return <p>Every account’s checks pass: a run on any of them can go live.</p>
  return (
    <p>
      A run can go live only on an account whose checks all pass:{' '}
      {waiting.map((a, i) => (
        <span key={a.name}>
          {i > 0 && '; '}
          {a.name}’s runs stay <ModeBadge mode="paper" size="sm" className="align-middle" /> {a.needs}
        </span>
      ))}
      .
    </p>
  )
}

/** Turn on live trading (A1, A2): the checks per client account, then LIVE typed. */
export function TurnOnLiveDialog({ checks, onTurnOn, onCancel }: { checks: LiveChecks; onTurnOn: (typed: string) => Promise<void>; onCancel: () => void }) {
  const [typed, setTyped] = useState('')
  const matches = typed === LIVE_WORD
  const columns = Math.max(1, checks.accounts.length)
  return (
    <AskDialog
      title="Turn on live trading?"
      confirm="Turn on live trading"
      tone="live"
      icon={<ToggleRightIcon data-icon="inline-start" />}
      wide
      disabled={!matches}
      onConfirm={() => onTurnOn(typed)}
      onCancel={onCancel}
    >
      <p>
        Runs you then make Live send real orders to the broker, with a client’s real money. Turning it on changes no run: every run stays{' '}
        <ModeBadge mode="paper" size="sm" className="align-middle" /> until you choose Live for it, on New strategy run or with Modify.
      </p>
      <Table className="text-foreground">
        <TableHeader>
          <TableRow>
            <TableHead>What a run needs to go live</TableHead>
            {checks.accounts.length === 0 ? <TableHead>Client accounts</TableHead> : checks.accounts.map((a) => <TableHead key={a.accountId}>{a.name}</TableHead>)}
          </TableRow>
        </TableHeader>
        <TableBody>
          <TableRow>
            <TableCell className="align-top">Logged in today</TableCell>
            {checks.accounts.length === 0 ? <Cell cell={{ tone: 'off', words: 'No client account linked' }} /> : checks.accounts.map((a) => <Cell key={a.accountId} cell={a.login} />)}
          </TableRow>
          <TableRow>
            <TableCell className="align-top">Algo ID for its orders</TableCell>
            {checks.accounts.length === 0 ? <Cell cell={{ tone: 'off', words: 'No client account linked' }} /> : checks.accounts.map((a) => <Cell key={a.accountId} cell={a.algo} />)}
          </TableRow>
          <TableRow>
            <TableCell className="align-top">Market Data with today’s list</TableCell>
            <Cell cell={checks.market} span={columns} />
          </TableRow>
          <TableRow>
            <TableCell className="align-top">Alert address</TableCell>
            <Cell cell={checks.alerts} span={columns} />
          </TableRow>
        </TableBody>
      </Table>
      <ChecksNote checks={checks} />
      <Field className="text-foreground">
        <FieldLabel htmlFor="live-typed">Type LIVE to turn it on</FieldLabel>
        <div className="flex items-center gap-2.5">
          <Input
            id="live-typed"
            value={typed}
            autoComplete="off"
            spellCheck={false}
            className="w-36 font-mono font-semibold tracking-[0.12em]"
            onChange={(e) => setTyped(e.target.value)}
            autoFocus
          />
          {matches && (
            <span className="flex items-center gap-1 text-muted-foreground">
              <CheckIcon aria-hidden="true" className="size-3.5" />
              matches
            </span>
          )}
        </div>
      </Field>
    </AskDialog>
  )
}

/** Turn off live trading (A3): asks once while no run is Live; otherwise names the live runs and cannot turn off. */
export function TurnOffLiveDialog({ liveRuns, onTurnOff, onOpenRuns, onCancel }: { liveRuns: RunCard[]; onTurnOff: () => Promise<void>; onOpenRuns: () => void; onCancel: () => void }) {
  if (liveRuns.length > 0)
    return (
      <Dialog open onOpenChange={(open) => !open && onCancel()}>
        <DialogContent className="sm:max-w-xl" showCloseButton={false}>
          <DialogHeader>
            <DialogTitle>Turn off live trading?</DialogTitle>
            <DialogDescription className="sr-only">Not while a run is Live</DialogDescription>
          </DialogHeader>
          <div className="flex flex-col gap-3 text-muted-foreground">
            <DangerAlert role="alert">
              <CircleXIcon />
              <AlertDescription>
                <span>
                  <b className="font-medium">Not while a run is Live.</b> Stop it with Stop &amp; square off, or Modify it to Paper, first. Then no live run is left without the switch.
                </span>
              </AlertDescription>
            </DangerAlert>
            <RunsList runs={liveRuns} />
          </div>
          <DialogFooter>
            <Button variant="outline" onClick={onCancel}>
              Cancel
            </Button>
            <Button variant="outline" onClick={onOpenRuns}>
              <ArrowUpRightIcon data-icon="inline-start" />
              Running strategies
            </Button>
            <Button disabled>
              <ToggleLeftIcon data-icon="inline-start" />
              Turn off live trading
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    )
  return (
    <AskDialog title="Turn off live trading?" confirm="Turn off live trading" tone="primary" icon={<ToggleLeftIcon data-icon="inline-start" />} onConfirm={onTurnOff} onCancel={onCancel}>
      <p className="text-foreground">
        No run is Live. The header then shows <ModeBadge mode="paper" size="sm" className="align-middle" /> and New strategy run offers Paper only. Every run keeps trading on paper as now.
      </p>
      <p>An audit entry records it. You can turn it on again at any time, typing LIVE.</p>
    </AskDialog>
  )
}
