// The app-wide strategy runs dialogs (brief ALG-8 F5, F6, E9, K1; approved previews' Dialog chips): Stop new orders,
// Allow new orders, Square off everything, Quit, Set paper money and Start a new paper period, and the Live switch's
// Turn on and Turn off (brief ALG-9 A1 to A3, liveDialogs). Mounted once in the shell and opened through
// lib/runsDialog from the header, the tray, the Dashboard and the runs pages. Each names the
// runs it acts on and PAPER (addendum F.4); the ones that trade or stop are red. Quit asks only while a run is not
// stopped, naming the runs that hold positions: nothing is watched once the app quits.
import { useEffect, useState, type ReactNode } from 'react'
import { CircleXIcon, OctagonXIcon, PlayIcon, PowerIcon, RotateCcwIcon, TriangleAlertIcon, WalletIcon } from 'lucide-react'
import { AlertDescription } from '@/components/ui/alert'
import { Field, FieldDescription, FieldError, FieldLabel } from '@/components/ui/field'
import { InputGroup, InputGroupAddon, InputGroupInput } from '@/components/ui/input-group'
import { useToday } from '@/hooks/use-today'
import { brand } from '@/lib/brand'
import { engine } from '@/lib/engine/api'
import { useAccounts } from '@/lib/engine/accounts'
import { useAlertAddressStatus } from '@/lib/engine/alertAddress'
import { useAppState } from '@/lib/engine/app'
import { useMarketData } from '@/lib/engine/marketData'
import { useRuns } from '@/lib/engine/runs'
import type { LedgerCard, RunCard, RunsPublished } from '@/lib/engine/types'
import { fmtInt, fmtShortDate, fmtTime, istDay } from '@/lib/format'
import { runsDialog, useRunsDialog } from '@/lib/runsDialog'
import { toast } from '@/lib/toast'
import { AskDialog } from './ask'
import { CheckboxLabel } from './form'
import { TurnOffLiveDialog, TurnOnLiveDialog } from './liveDialogs'
import { liveChecks } from './liveWords'
import { heldDirection, holdsSomething, quitQuestion } from './runWords'
import { RunsList } from './runsList'
import { DangerAlert, WarningAlert } from './surfaces'

/** "A, B and C". */
const and = (names: string[]) => (names.length <= 1 ? names.join('') : `${names.slice(0, -1).join(', ')} and ${names.at(-1)}`)

/** The times the runs' hedge buys or rolls happen at, for the checkboxes: "15:15". */
const timesOf = (runs: RunCard[], pick: (card: RunCard) => string | null, plan: string) => {
  const times = [...new Set(runs.map(pick).filter((t) => t !== null))].sort()
  return times.length ? times.join(', ') : plan
}

/** Stop new orders (F5), or change what still runs while they are stopped. */
function StopNewOrdersDialog({ published, change, today, onCancel }: { published: RunsPublished; change: boolean; today: string; onCancel: () => void }) {
  const runs = published.runs.filter((r) => r.status !== 'stopped')
  const [stopHedgeBuys, setStopHedgeBuys] = useState(change ? !published.switch.hedge_buys_run : true)
  const [stopRolls, setStopRolls] = useState(change ? !published.switch.rolls_run : true)
  const buyTimes = timesOf(runs, (r) => (r.settings.hedge_on ? r.settings.hedge_buy_at : null), '15:15')
  const sellTimes = timesOf(runs, (r) => (r.settings.hedge_on ? r.settings.hedge_sell_at : null), '09:16')
  const rollTimes = timesOf(runs, (r) => r.settings.roll_at, '13:30')
  const expiring = runs.filter((r) => r.positions.some((p) => p.kind !== 'hedge' && p.expiry === today))
  return (
    <AskDialog
      title={change ? 'Change what still runs while new orders are stopped?' : 'Stop new orders on every run?'}
      confirm={change ? 'Save' : 'Stop new orders'}
      tone={change ? 'primary' : 'destructive'}
      icon={change ? undefined : <OctagonXIcon data-icon="inline-start" />}
      wide
      onConfirm={async () => {
        await engine.stopNewOrders(!stopHedgeBuys, !stopRolls)
        runsDialog.close()
        toast.push({ tone: 'warn', title: change ? 'New orders stay stopped' : 'New orders stopped', body: 'Nothing new opens on any run until you allow new orders. Closing still happens.' })
      }}
      onCancel={onCancel}
    >
      <p>
        Nothing new opens on any run until you allow new orders, also after a restart. Closing still happens: Flat, the close of an opposite side, max loss, missing signals, the {sellTimes}{' '}
        hedge sales and Stop &amp; square off.
      </p>
      {runs.length > 0 ? <RunsList runs={runs} /> : <p>No run is following now.</p>}
      <div className="flex flex-wrap gap-1.5 text-foreground">
        <CheckboxLabel checked={stopHedgeBuys} onChange={setStopHedgeBuys}>
          Stop the hedge buys ({buyTimes})
        </CheckboxLabel>
        <CheckboxLabel checked={stopRolls} onChange={setStopRolls}>
          Stop the rolls ({rollTimes})
        </CheckboxLabel>
      </div>
      <p>Untick one to let it go on while new orders are stopped.</p>
      {stopRolls &&
        expiring.map((r) => (
          <WarningAlert key={r.run_id}>
            <TriangleAlertIcon />
            <AlertDescription>
              {r.label} holds {fmtShortDate(today).split(' ').slice(1).join(' ')} contracts, which expire today. While rolls are stopped they are squared off at {r.settings.roll_at} and nothing
              new opens.
            </AlertDescription>
          </WarningAlert>
        ))}
    </AskDialog>
  )
}

/** Allow new orders (F5): every run that is not paused or stopped can open positions again. */
function AllowNewOrdersDialog({ published, onCancel }: { published: RunsPublished; onCancel: () => void }) {
  const following = published.runs.filter((r) => r.status === 'following')
  const paused = published.runs.filter((r) => r.status === 'paused')
  const since = published.switch.since
  return (
    <AskDialog
      title="Allow new orders again?"
      confirm="Allow new orders"
      tone="primary"
      icon={<PlayIcon data-icon="inline-start" />}
      onConfirm={async () => {
        await engine.allowNewOrders()
        runsDialog.close()
        toast.push({ tone: 'info', title: 'New orders allowed', body: 'Every run that is not paused or stopped can open positions again.' })
      }}
      onCancel={onCancel}
    >
      <p>
        {since ? `New orders were stopped at ${fmtTime(since)} IST. ` : ''}Every run that is not paused or stopped can open positions again from its next message or timer
        {following.length ? ':' : '.'}
      </p>
      {following.length > 0 && <RunsList runs={following} />}
      {paused.length > 0 && (
        <p>
          {and(paused.map((r) => r.label))} {paused.length === 1 ? 'stays paused until you resume it.' : 'stay paused until you resume them.'}
        </p>
      )}
    </AskDialog>
  )
}

/** Square off everything (F6): every leg and hedge at once, buy orders first, and every run stops. */
function SquareOffEverythingDialog({ published, onCancel }: { published: RunsPublished; onCancel: () => void }) {
  const runs = published.runs.filter((r) => r.status !== 'stopped')
  const holding = runs.filter(holdsSomething)
  const empty = runs.filter((r) => !holdsSomething(r))
  return (
    <AskDialog
      title="Square off everything and stop every run?"
      confirm="Square off everything"
      icon={<OctagonXIcon data-icon="inline-start" />}
      wide
      onConfirm={async () => {
        await engine.squareOffEverything()
        runsDialog.close()
        toast.push({ tone: 'warn', title: 'Squaring off everything', body: 'Every run stops once its legs and hedge are squared off. Its records stay.' })
      }}
      onCancel={onCancel}
    >
      <p>{holding.length ? 'Every leg and hedge below is squared off at once, buy orders first, and every run stops. Its records stay.' : 'No run holds anything. Every run stops; its records stay.'}</p>
      {holding.length > 0 && <RunsList runs={holding} />}
      {holding.length > 0 && empty.length > 0 && (
        <p>
          {and(empty.map((r) => r.label))} {empty.length === 1 ? 'holds nothing and stops too.' : 'hold nothing and stop too.'}
        </p>
      )}
    </AskDialog>
  )
}

const quitNow = async () => {
  await engine.quit()
}

/** Quit (K1): asks while a run is not stopped, naming the runs that hold positions. */
function QuitDialog({ holders, held, noTray, onCancel }: { holders: RunCard[]; held: string; noTray: boolean; onCancel: () => void }) {
  return (
    <AskDialog title={`Quit ${brand.product}?`} confirm="Quit" icon={<PowerIcon data-icon="inline-start" />} onConfirm={quitNow} onCancel={onCancel}>
      {noTray && <p>This desktop shows no tray, so {brand.product} cannot keep running with its window closed.</p>}
      <p>
        {held} Once {brand.product} quits nothing is watched: no message is followed and no hedge, roll, max loss or missing-signal square-off happens until it starts again.
      </p>
      {holders.length > 0 && <RunsList runs={holders} />}
    </AskDialog>
  )
}

/** Quits at once: no run is following, so nothing stops being watched. */
function QuitAtOnce() {
  useEffect(() => {
    runsDialog.close()
    quitNow().catch((e: unknown) => toast.push({ tone: 'bad', title: `${brand.product} could not quit`, body: e instanceof Error ? e.message : String(e) }))
  }, [])
  return null
}

/** Whole rupees above zero, as typed (rule E9): "2,00,00,000" or "₹20000000". */
export function moneyError(text: string): string | null {
  const digits = text.trim().replace(/^₹\s*/, '').replaceAll(',', '').replaceAll(' ', '')
  if (!digits) return 'Type whole rupees above zero.'
  if (!/^\d+$/.test(digits) || Number(digits) < 1) return 'Type whole rupees above zero.'
  return null
}

function MoneyField({ id, label, value, onChange, hint }: { id: string; label: string; value: string; onChange: (v: string) => void; hint?: string }) {
  const [left, setLeft] = useState(false)
  const error = left ? moneyError(value) : null
  return (
    <Field data-invalid={!!error} className="text-foreground">
      <FieldLabel htmlFor={id}>{label}</FieldLabel>
      <InputGroup>
        <InputGroupInput id={id} className="font-mono" value={value} autoComplete="off" spellCheck={false} aria-invalid={!!error} onChange={(e) => onChange(e.target.value)} onBlur={() => setLeft(true)} autoFocus />
        <InputGroupAddon align="inline-end">
          <span className="text-muted-foreground">₹</span>
        </InputGroupAddon>
      </InputGroup>
      {error ? <FieldError>{error}</FieldError> : hint && <FieldDescription>{hint}</FieldDescription>}
    </Field>
  )
}

/** Set paper money (E9): the account's first paper period. */
export function PaperMoneyDialog({ accountName, onSet, onCancel }: { accountName: string; onSet: (money: string) => Promise<void>; onCancel: () => void }) {
  const [money, setMoney] = useState('')
  return (
    <AskDialog
      title={`Set paper money for ${accountName}`}
      confirm="Set paper money"
      tone="primary"
      icon={<WalletIcon data-icon="inline-start" />}
      disabled={moneyError(money) !== null}
      onConfirm={() => onSet(money)}
      onCancel={onCancel}
    >
      <MoneyField id="paper-money" label="Paper money" value={money} onChange={setMoney} hint="Whole rupees above zero" />
      <p>Every paper run on {accountName} uses it for margin and P&amp;L. To change it later, start a new paper period while nothing is open.</p>
    </AskDialog>
  )
}

/** What the account's runs hold, for "Not while anything is open": "NIFTY ADC TF #1 holds Long and …". */
function holdersWords(runs: RunCard[]): string {
  return and(runs.map((r) => `${r.label} ${r.operation ? 'has orders out' : `holds ${heldDirection(r) ?? 'positions'}`}`))
}

/** Start a new paper period (E9): only while nothing is open on the account. */
export function NewPeriodDialog({ ledger, holders, onStart, onCancel }: { ledger: LedgerCard; holders: RunCard[]; onStart: (money: string) => Promise<void>; onCancel: () => void }) {
  const [money, setMoney] = useState(ledger.period ? fmtInt(Number(ledger.period.money.split('.')[0])) : '')
  const open = !ledger.can_start_new_period
  return (
    <AskDialog
      title={`Start a new paper period for ${ledger.account_name}?`}
      confirm="Start new period"
      tone="primary"
      icon={<RotateCcwIcon data-icon="inline-start" />}
      wide
      disabled={open || moneyError(money) !== null}
      onConfirm={() => onStart(money)}
      onCancel={onCancel}
    >
      <MoneyField id="paper-period-money" label="Paper money for the new period" value={money} onChange={setMoney} />
      <p>Booked P&amp;L starts again from zero; this period’s records{ledger.period ? ` (from ${fmtShortDate(istDay(ledger.period.started_at))})` : ''} are kept.</p>
      {open && (
        <DangerAlert role="alert">
          <CircleXIcon />
          <AlertDescription>
            <span>
              <b className="font-medium">Not while anything is open.</b> {holders.length ? `${holdersWords(holders)} on ${ledger.account_name}. Square them off first.` : 'Square off what is open first.'}
            </span>
          </AlertDescription>
        </DangerAlert>
      )}
    </AskDialog>
  )
}

/** Turn on live trading, with every linked account's checks as they stand now. */
function TurnOnLive({ today, onCancel }: { today: string; onCancel: () => void }) {
  const accounts = useAccounts((s) => s.accounts).data ?? []
  const market = useMarketData().data ?? null
  const address = useAlertAddressStatus().data ?? null
  return (
    <TurnOnLiveDialog
      checks={liveChecks(accounts, market, address, today)}
      onTurnOn={async (typed) => {
        await engine.turnOnLive(typed)
        runsDialog.close()
        toast.push({ tone: 'warn', title: 'Live trading is on', body: 'Every run stays PAPER until you choose Live for it, on New strategy run or with Modify.' })
      }}
      onCancel={onCancel}
    />
  )
}

/** The dialog open now, if any; mounted once in the shell, which opens Running strategies for it. */
export function RunsDialogs({ onOpenRunning }: { onOpenRunning: () => void }) {
  const state = useRunsDialog()
  const running = useAppState()?.state === 'running'
  const published = useRuns().data
  const today = useToday()
  const close = runsDialog.close
  if (state.kind === 'closed') return null
  if (state.kind === 'quit') {
    const question = running && published ? quitQuestion(published.runs) : null
    return question ? <QuitDialog {...question} noTray={state.noTray} onCancel={close} /> : <QuitAtOnce />
  }
  if (!published) return null
  if (state.kind === 'live_on') return <TurnOnLive today={today} onCancel={close} />
  if (state.kind === 'live_off')
    return (
      <TurnOffLiveDialog
        liveRuns={published.runs.filter((r) => r.status !== 'stopped' && r.mode === 'live')}
        onTurnOff={async () => {
          await engine.turnOffLive()
          close()
          toast.push({ tone: 'info', title: 'Live trading is off', body: 'The header shows PAPER and New strategy run offers Paper only.' })
        }}
        onOpenRuns={() => {
          close()
          onOpenRunning()
        }}
        onCancel={close}
      />
    )
  let dialog: ReactNode = null
  if (state.kind === 'stop_new_orders') dialog = <StopNewOrdersDialog published={published} change={state.change} today={today} onCancel={close} />
  else if (state.kind === 'allow_new_orders') dialog = <AllowNewOrdersDialog published={published} onCancel={close} />
  else if (state.kind === 'square_off_everything') dialog = <SquareOffEverythingDialog published={published} onCancel={close} />
  else if (state.kind === 'paper_money' || state.kind === 'new_period') {
    const ledger = published.ledgers.find((l) => l.account_id === state.accountId)
    if (!ledger) return null
    if (state.kind === 'paper_money')
      dialog = (
        <PaperMoneyDialog
          accountName={ledger.account_name}
          onSet={async (money) => {
            await engine.setPaperMoney(ledger.account_id, money)
            close()
            toast.push({ tone: 'info', title: `Paper money set for ${ledger.account_name}`, body: 'Every paper run on the account uses it for margin and P&L.' })
          }}
          onCancel={close}
        />
      )
    else
      dialog = (
        <NewPeriodDialog
          ledger={ledger}
          holders={published.runs.filter((r) => r.account_id === ledger.account_id && r.status !== 'stopped' && holdsSomething(r))}
          onStart={async (money) => {
            await engine.newPaperPeriod(ledger.account_id, money)
            close()
            toast.push({ tone: 'info', title: `New paper period for ${ledger.account_name}`, body: 'Booked P&L starts again from zero; the earlier period’s records are kept.' })
          }}
          onCancel={close}
        />
      )
  }
  return dialog
}
