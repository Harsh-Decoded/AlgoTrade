// Modify (brief ALG-8 F2, PICK 26; approved preview, Dialog chips "Modify" and "Modify: save"): the run's settings in
// the plan's order, with the client account, the strategy and the instrument locked (start a new run for those).
// "Save and restart…" asks first and says every step: no new orders for the run, its legs and hedge squared off, the
// new settings saved with an audit entry, and the run starts again with the start setting (rule A6). It keeps its
// number, its records and its P&L since start. A field the engine refuses takes the form back with its words.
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
import type { RunCard, RunForm, RunPlan } from '@/lib/engine/types'
import { fmtInt } from '@/lib/format'

/** What Modify does, step by step, for the run as it is now (F2). */
export function modifySteps(card: RunCard, plan: RunPlan | undefined): string[] {
  const direction = heldDirection(card)
  const order = squareOffWords(card.positions)
  const lots = `${fmtInt(card.lots)} ${card.lots === 1 ? 'lot' : 'lots'}`
  const squareOff =
    card.operation !== null
      ? 'Orders already out finish first; then what it holds is squared off.'
      : direction && order
        ? `The ${direction} is squared off: ${order}, ${lots} each.`
        : order
          ? `What it holds is squared off: ${order}.`
          : 'It holds nothing, so nothing is squared off.'
  const atStart = plan?.will_do.find((l) => l.key === 'at_start')
  const expiry = plan?.will_do.find((l) => l.key === 'expiry')
  const again = atStart && atStart.tone !== 'note' ? `The run starts again: ${atStart.words}.` : 'The run starts again with the new settings and the start setting (rule A6).'
  const uses = expiry && expiry.tone === 'ok' ? ` New trades use ${expiry.words}.` : ''
  return ['No new orders for this run from now.', squareOff, 'The new settings are saved (audit entry, before and after).', `${again}${uses}`]
}

function ChangeList({ changes }: { changes: SettingChange[] }) {
  return (
    <KeyValues
      className="px-0 text-foreground"
      rows={changes.map((c) => ({
        name: c.name,
        value: (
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
  return (
    <AskDialog
      title={`Save and restart ${card.label}?`}
      lead={
        <span className="flex flex-wrap items-center gap-1.5">
          <ModeBadge mode={card.mode} size="sm" />
          {card.strategy_name} on {card.instrument} · {card.account_name}
        </span>
      }
      confirm="Save and restart"
      cancel="Back"
      wide
      onConfirm={onSave}
      onCancel={onBack}
    >
      <ChangeList changes={changes} />
      <ol className="flex list-decimal flex-col gap-1 pl-5 text-foreground">
        {modifySteps(card, plan.data).map((step) => (
          <li key={step}>{step}</li>
        ))}
      </ol>
      <p>It keeps its number, its records and its P&amp;L since start, so max loss keeps counting.</p>
    </AskDialog>
  )
}

export function ModifyDialog({ card, options, onSave, onCancel }: { card: RunCard; options: FieldOptions; onSave: (form: RunForm) => Promise<void>; onCancel: () => void }) {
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
        />
        <WarningAlert>
          <TriangleAlertIcon />
          <AlertDescription>
            Saving stops the run first: its legs and hedge are squared off, the settings saved, and it starts again. Client account, strategy and instrument cannot change: start a new
            run for those.
          </AlertDescription>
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
