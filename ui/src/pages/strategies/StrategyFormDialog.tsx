// "Add a strategy" and "Edit <name>" (approved preview, dialogs Add strategy and Edit; rules A5-A10). A preset fills
// every field from the plan; any field can be changed before saving. The name is fixed once saved. In Edit a new
// candle length asks first, because the strategy's TradingView alerts must then be made again (rule A7). Saving a new
// strategy makes its secret code in the key store; the window never sees it.
import { useState, type FormEvent } from 'react'
import { ArrowLeftIcon, CheckIcon, CircleXIcon, ClockIcon, InfoIcon, LockIcon, ShieldCheckIcon } from 'lucide-react'
import { Alert, AlertDescription } from '@/components/ui/alert'
import { Button } from '@/components/ui/button'
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog'
import { Field, FieldContent, FieldDescription, FieldError, FieldGroup, FieldLabel, FieldLegend, FieldSet, FieldTitle } from '@/components/ui/field'
import { Input } from '@/components/ui/input'
import { InputGroup, InputGroupAddon, InputGroupInput } from '@/components/ui/input-group'
import { NativeSelect, NativeSelectOption } from '@/components/ui/native-select'
import { RadioGroup, RadioGroupItem } from '@/components/ui/radio-group'
import { Spinner } from '@/components/ui/spinner'
import { CheckboxLabel } from '@/components/app/form'
import { Segmented } from '@/components/app/segmented'
import { DangerAlert, TallDialogContent } from '@/components/app/surfaces'
import { CANDLE_MINUTES, MAX_WATCH_SECS, SIDES, candleWords, durationWords, parseDuration } from '@/components/app/strategyWords'
import { brand } from '@/lib/brand'
import { EngineError, type StrategyForm, type StrategySettings } from '@/lib/engine/api'
import type { PresetName, PresetView, SideName, StrategiesView, StrategyView } from '@/lib/engine/types'

/** The form as typed: times as words ("1 min 30 s"), the candle length as minutes (0: not picked yet). */
type Values = { preset: PresetName; name: string; candle: number; sides: SideName[]; alertAfter: string; squareOffAfter: string }

type FormField = 'name' | 'candle' | 'sides' | 'times'

type Errors = Partial<Record<FormField, string>> & { form?: { detail: string; traceId: string | null } }

/** The engine's refusal codes that belong to one field (the rest show under the form). */
const FIELD_OF: Record<string, FormField> = {
  'strategies.invalid_name': 'name',
  'strategies.name_taken': 'name',
  'strategies.invalid_candle': 'candle',
  'strategies.no_side': 'sides',
  'strategies.invalid_times': 'times',
}

const NAME_RE = /^[A-Za-z0-9 _-]+$/

function fromPreset(preset: PresetView): Values {
  return {
    preset: preset.preset,
    name: preset.name,
    candle: preset.candle_minutes ?? 0,
    sides: [...preset.sides],
    alertAfter: preset.alert_after_secs === null ? '' : durationWords(preset.alert_after_secs),
    squareOffAfter: preset.square_off_after_secs === null ? '' : durationWords(preset.square_off_after_secs),
  }
}

function fromStrategy(s: StrategyView): Values {
  return {
    preset: s.preset,
    name: s.name,
    candle: s.candle_minutes,
    sides: [...s.sides],
    alertAfter: durationWords(s.alert_after_secs),
    squareOffAfter: durationWords(s.square_off_after_secs),
  }
}

/** The form's checks before it goes to the engine (the engine checks them again, rules A6-A9). */
export function checkValues(v: Values, editing: boolean): { errors: Errors; settings: StrategySettings | null } {
  const errors: Errors = {}
  const name = v.name.trim()
  if (!editing) {
    if (!name) errors.name = 'Give the strategy a name, such as ADC TF.'
    else if (name.length > 32) errors.name = 'The name can have at most 32 characters.'
    else if (!NAME_RE.test(name)) errors.name = 'The name can hold only letters, digits, spaces, - and _.'
  }
  if (!v.candle) errors.candle = 'Pick the candle length of the chart the alerts run on.'
  if (v.sides.length === 0) errors.sides = 'Pick at least one side the strategy sends.'
  const alert = parseDuration(v.alertAfter)
  const squareOff = parseDuration(v.squareOffAfter)
  if (alert === null || squareOff === null) errors.times = 'Write each time as 1 min 30 s, 5 min or 45 s.'
  else if (alert > MAX_WATCH_SECS || squareOff > MAX_WATCH_SECS) errors.times = 'Both times can be at most 120 minutes.'
  else if (v.candle && alert <= v.candle * 60) errors.times = 'The alert time must be longer than one candle.'
  else if (squareOff <= alert) errors.times = 'The square-off time must be longer than the alert time.'
  if (Object.keys(errors).length > 0 || alert === null || squareOff === null) return { errors, settings: null }
  return {
    errors,
    settings: {
      candle_minutes: v.candle,
      sends_long: v.sides.includes('long'),
      sends_short: v.sides.includes('short'),
      sends_flat: v.sides.includes('flat'),
      alert_after_secs: alert,
      square_off_after_secs: squareOff,
    },
  }
}

const sameSettings = (a: StrategySettings, s: StrategyView) =>
  a.candle_minutes === s.candle_minutes &&
  a.sends_long === s.sides.includes('long') &&
  a.sends_short === s.sides.includes('short') &&
  a.sends_flat === s.sides.includes('flat') &&
  a.alert_after_secs === s.alert_after_secs &&
  a.square_off_after_secs === s.square_off_after_secs

/** "1 alert: NIFTY", "2 alerts: NIFTY and BANKNIFTY"; null without any. */
export function alertsWords(s: StrategyView): string | null {
  const names = s.rows.map((r) => r.instrument)
  if (names.length === 0) return null
  const list = names.length === 1 ? names[0] : `${names.slice(0, -1).join(', ')} and ${names[names.length - 1]}`
  return `${names.length} alert${names.length === 1 ? '' : 's'}: ${list}`
}

export type StrategyFormProps = {
  /** Add, or Edit this strategy */
  strategy: StrategyView | null
  presets: PresetView[]
  keyStore: StrategiesView['key_store']
  onAdd: (form: StrategyForm) => Promise<void>
  onEdit: (strategy: StrategyView, settings: StrategySettings) => Promise<void>
  onCancel: () => void
}

export function StrategyFormDialog({ strategy, presets, keyStore, onAdd, onEdit, onCancel }: StrategyFormProps) {
  const editing = strategy !== null
  const firstPreset = presets[0]
  const [values, setValues] = useState<Values>(() => (strategy ? fromStrategy(strategy) : firstPreset ? fromPreset(firstPreset) : { preset: 'other', name: '', candle: 0, sides: ['long', 'short', 'flat'], alertAfter: '', squareOffAfter: '' }))
  const [errors, setErrors] = useState<Errors>({})
  const [busy, setBusy] = useState(false)
  /** Edit with a new candle length: the settings wait for the operator's yes (rule A7). */
  const [confirming, setConfirming] = useState<StrategySettings | null>(null)

  const set = (patch: Partial<Values>) => setValues((v) => ({ ...v, ...patch }))
  const pickPreset = (preset: PresetName) => {
    const p = presets.find((x) => x.preset === preset)
    if (p) setValues(fromPreset(p))
    setErrors({})
  }
  const toggleSide = (side: SideName, on: boolean) =>
    set({ sides: SIDES.map((s) => s.side).filter((s) => (s === side ? on : values.sides.includes(s))) })

  const send = async (settings: StrategySettings) => {
    setBusy(true)
    try {
      if (strategy) await onEdit(strategy, settings)
      else await onAdd({ ...settings, preset: values.preset, name: values.name.trim() })
    } catch (error) {
      setConfirming(null)
      if (error instanceof EngineError) {
        const field = FIELD_OF[error.problem.code]
        setErrors(field ? { [field]: error.problem.detail } : { form: { detail: error.problem.detail, traceId: error.problem.trace_id } })
      } else setErrors({ form: { detail: error instanceof Error ? error.message : String(error), traceId: null } })
    } finally {
      setBusy(false)
    }
  }

  const submit = (e: FormEvent) => {
    e.preventDefault()
    if (busy) return
    const { errors: found, settings } = checkValues(values, editing)
    setErrors(found)
    if (!settings) return
    if (strategy && sameSettings(settings, strategy)) return onCancel()
    if (strategy && settings.candle_minutes !== strategy.candle_minutes) return setConfirming(settings)
    void send(settings)
  }

  if (strategy && confirming) {
    const alerts = alertsWords(strategy)
    return (
      <Dialog open onOpenChange={(open) => !open && !busy && onCancel()}>
        <DialogContent className="sm:max-w-md" showCloseButton={false}>
          <DialogHeader>
            <DialogTitle>
              Change {strategy.name}’s candle length to {candleWords(confirming.candle_minutes)}?
            </DialogTitle>
            <DialogDescription>
              {strategy.name}’s TradingView alerts must then be made again on charts with {confirming.candle_minutes}-minute candles{alerts ? ` (${alerts})` : ''}. Until then its
              messages are ignored as not on the strategy’s candles.
            </DialogDescription>
          </DialogHeader>
          <DialogFooter>
            <Button variant="outline" disabled={busy} onClick={() => setConfirming(null)}>
              <ArrowLeftIcon data-icon="inline-start" />
              Back
            </Button>
            <Button disabled={busy} onClick={() => void send(confirming)}>
              {busy ? <Spinner data-icon="inline-start" /> : <CheckIcon data-icon="inline-start" />}
              Change candle length
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    )
  }

  const where =
    keyStore === 'memory'
      ? 'Saving makes the strategy’s secret code and keeps it in memory only (development setting): it is gone when the app closes. You copy it into the script’s settings in TradingView.'
      : 'Saving makes the strategy’s secret code and keeps it only in this computer’s key store. You copy it into the script’s settings in TradingView.'
  return (
    <Dialog open onOpenChange={(open) => !open && !busy && onCancel()}>
      <TallDialogContent className="sm:max-w-xl" showCloseButton={false}>
        <form onSubmit={submit} noValidate className="flex flex-col gap-4">
          <DialogHeader>
            <DialogTitle>{strategy ? `Edit ${strategy.name}` : 'Add a strategy'}</DialogTitle>
            {!editing && <DialogDescription>{brand.product} keeps only what it needs to check each message; the rules stay in the TradingView script.</DialogDescription>}
          </DialogHeader>
          <FieldGroup className="gap-3.5">
            {!editing && (
              <FieldSet>
                <FieldLegend variant="label">Start from</FieldLegend>
                <RadioGroup value={values.preset} onValueChange={(v) => pickPreset(v as PresetName)} className="grid-cols-3 gap-2" aria-label="Start from">
                  {presets.map((p) => (
                    <FieldLabel key={p.preset} htmlFor={`preset-${p.preset}`}>
                      <Field orientation="horizontal">
                        <RadioGroupItem value={p.preset} id={`preset-${p.preset}`} disabled={busy} />
                        <FieldContent>
                          <FieldTitle>{p.label}</FieldTitle>
                          <FieldDescription className="text-xs">{p.preset === 'other' ? 'Blank' : 'From the plan'}</FieldDescription>
                        </FieldContent>
                      </Field>
                    </FieldLabel>
                  ))}
                </RadioGroup>
                <FieldDescription>A preset fills every field below from the plan; any field can be changed before saving.</FieldDescription>
              </FieldSet>
            )}
            {!editing && (
              <Field>
                <FieldLabel>Where the rules run</FieldLabel>
                <span className="w-fit">
                  <Segmented
                    label="Where the rules run"
                    value="tradingview"
                    onChange={() => undefined}
                    options={[
                      { value: 'tradingview', label: 'TradingView' },
                      { value: 'built_in', label: `Built into ${brand.product} · later`, disabled: true, title: 'A later phase (plan decision 15)' },
                    ]}
                  />
                </span>
              </Field>
            )}
            <div className="grid gap-3.5 sm:grid-cols-2">
              <Field data-invalid={!!errors.name}>
                <FieldLabel htmlFor="strategy-name">Name</FieldLabel>
                {editing ? (
                  <InputGroup data-disabled="true">
                    <InputGroupAddon>
                      <LockIcon />
                    </InputGroupAddon>
                    <InputGroupInput id="strategy-name" value={values.name} disabled readOnly />
                  </InputGroup>
                ) : (
                  <Input
                    id="strategy-name"
                    placeholder="Such as ADC TF"
                    autoComplete="off"
                    spellCheck={false}
                    maxLength={32}
                    value={values.name}
                    disabled={busy}
                    aria-invalid={!!errors.name}
                    onChange={(e) => set({ name: e.target.value })}
                  />
                )}
                {errors.name ? (
                  <FieldError>{errors.name}</FieldError>
                ) : (
                  <FieldDescription>
                    {editing ? 'Fixed: TradingView alerts and the records carry it.' : 'What its messages carry as strategy. 1 to 32 letters, digits, spaces, - or _. Fixed once saved.'}
                  </FieldDescription>
                )}
              </Field>
              <Field data-invalid={!!errors.candle}>
                <FieldLabel htmlFor="strategy-candle">Candle length</FieldLabel>
                <NativeSelect
                  id="strategy-candle"
                  className="w-full"
                  value={String(values.candle)}
                  disabled={busy}
                  aria-invalid={!!errors.candle}
                  onChange={(e) => set({ candle: Number(e.target.value) })}
                >
                  {values.candle === 0 && (
                    <NativeSelectOption value="0" disabled>
                      Pick a length
                    </NativeSelectOption>
                  )}
                  {CANDLE_MINUTES.map((m) => (
                    <NativeSelectOption key={m} value={String(m)}>
                      {candleWords(m)}
                    </NativeSelectOption>
                  ))}
                </NativeSelect>
                {errors.candle ? (
                  <FieldError>{errors.candle}</FieldError>
                ) : (
                  <FieldDescription>
                    {strategy
                      ? `A new length asks first: ${strategy.name}’s alerts must then be made again on charts with the new candles.`
                      : 'The chart the alerts run on. Candles count from 09:15 IST.'}
                  </FieldDescription>
                )}
              </Field>
            </div>
            <FieldSet data-invalid={!!errors.sides}>
              <FieldLegend variant="label">Sides it sends</FieldLegend>
              <div className="flex flex-wrap gap-1.5">
                {SIDES.map((s) => (
                  <CheckboxLabel key={s.side} checked={values.sides.includes(s.side)} disabled={busy} invalid={!!errors.sides} onChange={(on) => toggleSide(s.side, on)}>
                    {s.word}
                  </CheckboxLabel>
                ))}
              </div>
              {errors.sides ? <FieldError>{errors.sides}</FieldError> : !editing && <FieldDescription>A message with any other side is rejected.</FieldDescription>}
            </FieldSet>
            <div className="flex flex-col gap-2">
              <div className="grid gap-3.5 sm:grid-cols-2">
                <Field data-invalid={!!errors.times}>
                  <FieldLabel htmlFor="strategy-alert-after">Missing-signal alert after</FieldLabel>
                  <InputGroup>
                    <InputGroupAddon>
                      <ClockIcon />
                    </InputGroupAddon>
                    <InputGroupInput
                      id="strategy-alert-after"
                      placeholder="Such as 1 min 30 s"
                      autoComplete="off"
                      spellCheck={false}
                      value={values.alertAfter}
                      disabled={busy}
                      aria-invalid={!!errors.times}
                      onChange={(e) => set({ alertAfter: e.target.value })}
                    />
                  </InputGroup>
                </Field>
                <Field data-invalid={!!errors.times}>
                  <FieldLabel htmlFor="strategy-square-off-after">Square off after</FieldLabel>
                  <InputGroup>
                    <InputGroupAddon>
                      <ClockIcon />
                    </InputGroupAddon>
                    <InputGroupInput
                      id="strategy-square-off-after"
                      placeholder="Such as 5 min"
                      autoComplete="off"
                      spellCheck={false}
                      value={values.squareOffAfter}
                      disabled={busy}
                      aria-invalid={!!errors.times}
                      onChange={(e) => set({ squareOffAfter: e.target.value })}
                    />
                  </InputGroup>
                </Field>
              </div>
              {errors.times ? (
                <FieldError>{errors.times}</FieldError>
              ) : (
                <FieldDescription>
                  Defaults for new runs; each run can change its own. Alert time over one candle, square-off time over the alert time, both at most 120 min.
                </FieldDescription>
              )}
            </div>
          </FieldGroup>
          {errors.form ? (
            <DangerAlert role="alert">
              <CircleXIcon />
              <AlertDescription>
                <span>
                  {errors.form.detail}
                  {errors.form.traceId && (
                    <span className="text-muted-foreground">
                      {' '}
                      Trace id <span className="font-mono">{errors.form.traceId}</span>
                    </span>
                  )}
                </span>
              </AlertDescription>
            </DangerAlert>
          ) : editing ? (
            <Alert>
              <InfoIcon />
              <AlertDescription>New times are used by runs started afterwards. A message is checked with the settings in force when it arrives.</AlertDescription>
            </Alert>
          ) : (
            <Alert>
              <ShieldCheckIcon />
              <AlertDescription>{where}</AlertDescription>
            </Alert>
          )}
          <DialogFooter>
            <Button type="button" variant="outline" disabled={busy} onClick={onCancel}>
              Cancel
            </Button>
            <Button type="submit" disabled={busy}>
              {busy ? <Spinner data-icon="inline-start" /> : <CheckIcon data-icon="inline-start" />}
              {busy ? 'Saving' : editing ? 'Save' : 'Save strategy'}
            </Button>
          </DialogFooter>
        </form>
      </TallDialogContent>
    </Dialog>
  )
}
