// Modify (brief ALG-8 F2, PICK 26; approved preview, Dialog chips "Modify" and "Modify: save"): the run's settings in
// the plan's order, with the client account, the strategy and the instrument locked (start a new run for those).
// "Save and restart…" asks first and says every step: no new orders for the run, its legs and hedge squared off, the
// new settings saved with an audit entry, and the run starts again with the start setting (rule A6). It keeps its
// number, its records and its P&L since start. A field the engine refuses takes the form back with its words. Modify
// also turns a paper run Live or a live run Paper (brief ALG-9 B4, B5; approved preview "Modify: Mode Live" and
// "Modify: save"): going live holds the quantity at 1 lot and shows Live orders; a change of mode starts the run's P&L
// since start again, and the save step says LIVE in its button.
import { useState } from 'react'
import { useQuery } from '@tanstack/react-query'
import { TriangleAlertIcon } from 'lucide-react'
import { AlertDescription } from '@/components/ui/alert'
import { Button } from '@/components/ui/button'
import { Dialog, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog'
import { AskDialog } from '@/components/app/ask'
import { ModeBadge } from '@/components/app/badges'
import { KeyValues } from '@/components/app/data'
import {
  RunFields,
  changesOf,
  checkValues,
  errorsFromEngine,
  toForm,
  valuesOf,
  type FieldOptions,
  type RunErrors,
  type RunField,
  type RunValues,
  type SettingChange,
} from '@/components/app/runFields'
import { heldDirection, squareOffWords } from '@/components/app/runWords'
import { TallDialogContent, WarningAlert } from '@/components/app/surfaces'
import { EngineError, engine } from '@/lib/engine/api'
import type { RunCard, RunForm, RunPlan, TradingMode } from '@/lib/engine/types'
import { fmtInt } from '@/lib/format'

/**
 * What Modify does, step by step, for the run as it is now (F2). `mode` is the mode it starts again in: a change of mode
 * says where the run squares off and where it starts again (brief ALG-9 B4).
 */
export function modifySteps(card: RunCard, plan: RunPlan | undefined, mode: TradingMode = card.mode): string[] {
  const direction = heldDirection(card)
  const order = squareOffWords(card.positions)
  const lots = `${fmtInt(card.lots)} ${card.lots === 1 ? 'lot' : 'lots'}`
  const changes = mode !== card.mode
  const where = changes || card.mode === 'live' ? (card.mode === 'live' ? ' at the broker' : ' in the paper ledger') : ''
  const squareOff =
    card.operation !== null
      ? 'Orders already out finish first; then what it holds is squared off.'
      : direction && order
        ? `The ${direction} is squared off${where}: ${order}, ${lots} each.`
        : order
          ? `What it holds is squared off${where}: ${order}.`
          : 'It holds nothing, so nothing is squared off.'
  const atStart = plan?.will_do.find((l) => l.key === 'at_start')
  const expiry = plan?.will_do.find((l) => l.key === 'expiry')
  const startsAgain = !changes ? 'The run starts again' : mode === 'live' ? `The run starts again LIVE at the broker for ${card.account_name}` : 'The run starts again on paper'
  const again = atStart && atStart.tone !== 'note' ? `${startsAgain}: ${atStart.words}.` : `${startsAgain} with the new settings and the start setting (rule A6).`
  const uses = expiry && expiry.tone === 'ok' ? ` New trades use ${expiry.words}.` : ''
  const real = changes && mode === 'live' ? ' Its orders are real.' : ''
  return ['No new orders for this run from now.', squareOff, 'The new settings are saved (audit entry, before and after).', `${again}${uses}${real}`]
}

/** What the run keeps (F2), and for a change of mode that its money starts again (brief ALG-9 B5, PICK 96). */
export function keepsWords(card: RunCard, mode: TradingMode): string {
  if (mode === card.mode) return 'It keeps its number, its records and its P&L since start, so max loss keeps counting.'
  return mode === 'live'
    ? 'It keeps its number and its records. Its P&L since start begins again at ₹0, live: paper money and live money are never added together, and max loss counts live money only.'
    : 'It keeps its number and its records. Its P&L since start begins again at ₹0, on paper: paper money and live money are never added together.'
}

function ChangeList({ changes }: { changes: SettingChange[] }) {
  return (
    <KeyValues
      className="px-0 text-foreground"
      rows={changes.map((c) => ({
        name: c.name,
        value:
          c.before === null ? (
            <b className="font-medium">{c.after}</b>
          ) : (
            <span>
              {c.before} → <b className="font-medium">{c.after}</b>
            </span>
          ),
      }))}
    />
  )
}

/** The second step: every change and every step, then Save and restart. */
function SaveDialog({ card, changes, form, onSave, onBack }: { card: RunCard; changes: SettingChange[]; form: RunForm; onSave: () => Promise<void>; onBack: () => void }) {
  // what the run does when it starts again, worked out by the engine as for a new run with these settings
  const plan = useQuery({ queryKey: ['engine', 'run-plan', 'modify', card.run_id, form], queryFn: () => engine.runPlan(form), retry: false, staleTime: 10_000 })
  const live = form.mode === 'live'
  return (
    <AskDialog
      title={`Save and restart ${card.label}?`}
      lead={
        <span className="flex flex-wrap items-center gap-1.5">
          <ModeBadge mode={card.mode} size="sm" />
          {form.mode !== card.mode && (
            <>
              → <ModeBadge mode={form.mode} size="sm" />
            </>
          )}
          {card.strategy_name} on {card.instrument} · {card.account_name}
        </span>
      }
      confirm={live ? 'Save and restart LIVE' : 'Save and restart'}
      tone={live ? 'live' : 'destructive'}
      cancel="Back"
      wide
      onConfirm={onSave}
      onCancel={onBack}
    >
      <ChangeList changes={changes} />
      <ol className="flex list-decimal flex-col gap-1 pl-5 text-foreground">
        {modifySteps(card, plan.data, form.mode).map((step) => (
          <li key={step}>{step}</li>
        ))}
      </ol>
      <p>{keepsWords(card, form.mode)}</p>
    </AskDialog>
  )
}

/** The warning under Modify's form (F2; brief ALG-9 B4): where the run squares off and where it starts again. */
export function modifyWarning(card: RunCard, mode: TradingMode): string {
  const direction = heldDirection(card)
  const what = direction ? `its ${direction}` : 'its legs and hedge'
  const rest = 'Client account, strategy and instrument cannot change: start a new run for those.'
  if (mode !== card.mode && mode === 'live') return `Saving stops the run first: ${what} is squared off in the paper ledger, the settings saved, and it starts again LIVE, at the broker. ${rest}`
  if (mode !== card.mode) return `Saving stops the run first: ${what} is squared off at the broker, the settings saved, and it starts again on paper. ${rest}`
  if (card.mode === 'live') return `Saving stops the run first: ${what} is squared off at the broker, the settings saved, and it starts again LIVE. ${rest}`
  return `Saving stops the run first: its legs and hedge are squared off, the settings saved, and it starts again. ${rest}`
}

export function ModifyDialog({
  card,
  options,
  liveSwitchOn = false,
  onSave,
  onCancel,
}: {
  card: RunCard
  options: FieldOptions
  /** live trading is on: Mode offers Live (brief ALG-9 B4) */
  liveSwitchOn?: boolean
  onSave: (form: RunForm) => Promise<void>
  onCancel: () => void
}) {
  const [before] = useState<RunValues>(() => valuesOf(card))
  const [values, setValues] = useState<RunValues>(before)
  const [errors, setErrors] = useState<RunErrors>({})
  const [step, setStep] = useState<'form' | 'save'>('form')
  const candle = card.candle_minutes
  const set = (change: Partial<RunValues>) => setValues((v) => ({ ...v, ...change }))
  const onLeave = (field: RunField) => setErrors((e) => ({ ...e, [field]: checkValues(values, candle)[field] }))
  const checked = checkValues(values, candle)
  const valid = Object.keys(checked).length === 0
  const changes = valid ? changesOf(before, values, card.lot_size, card.strategy_name) : []
  const next = () => {
    setErrors(checked)
    if (valid && changes.length > 0) setStep('save')
  }
  const save = async () => {
    try {
      await onSave(toForm(values))
    } catch (error) {
      // a field refused by the engine goes back to the form, next to the field
      if (error instanceof EngineError && error.problem.fields) {
        setErrors(errorsFromEngine(error.problem.fields))
        setStep('form')
        return
      }
      throw error
    }
  }
  if (step === 'save') return <SaveDialog card={card} changes={changes} form={toForm(values)} onSave={save} onBack={() => setStep('form')} />
  return (
    <Dialog open onOpenChange={(open) => !open && onCancel()}>
      <TallDialogContent className="sm:max-w-3xl" showCloseButton={false}>
        <DialogHeader>
          <DialogTitle>Modify {card.label}</DialogTitle>
          <DialogDescription className="sr-only">The run’s settings; saving stops the run first and starts it again.</DialogDescription>
        </DialogHeader>
        <RunFields
          values={values}
          set={set}
          errors={errors}
          onLeave={onLeave}
          options={options}
          locked={{ account: card.account_name, strategy: card.strategy_name, instrument: card.instrument }}
          was={card}
          liveSwitchOn={liveSwitchOn}
        />
        <WarningAlert>
          <TriangleAlertIcon />
          <AlertDescription>{modifyWarning(card, values.mode)}</AlertDescription>
        </WarningAlert>
        <DialogFooter className="items-center">
          {valid && changes.length === 0 && <span className="mr-auto text-muted-foreground">Nothing changed yet.</span>}
          <Button variant="outline" onClick={onCancel}>
            Cancel
          </Button>
          <Button disabled={valid && changes.length === 0} onClick={next}>
            Save and restart…
          </Button>
        </DialogFooter>
      </TallDialogContent>
    </Dialog>
  )
}
