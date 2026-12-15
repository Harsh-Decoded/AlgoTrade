// The Strategies screen's other dialogs (approved preview): the ones that ask first (New code, Retire, Remove alert,
// rules A10, A11 and D5), Add alert (rule D2: an instrument from the latest instrument list and the name its messages
// carry), Add script copy (rule E3: the text pasted or from a .pine or .txt file, a version label, the values it runs
// with) and View script copy (read-only, with Copy).
import { useMemo, useRef, useState, type ChangeEvent, type FormEvent, type ReactNode } from 'react'
import { useQuery } from '@tanstack/react-query'
import { CalendarDaysIcon, CheckIcon, CirclePlusIcon, CircleXIcon, CopyIcon, InfoIcon, PlusIcon, TriangleAlertIcon, UploadIcon, XIcon } from 'lucide-react'
import { Alert, AlertDescription } from '@/components/ui/alert'
import { Button } from '@/components/ui/button'
import { Command, CommandEmpty, CommandInput, CommandItem, CommandList } from '@/components/ui/command'
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog'
import { Field, FieldDescription, FieldError, FieldGroup, FieldLabel, FieldTitle } from '@/components/ui/field'
import { Input } from '@/components/ui/input'
import { InputGroup, InputGroupAddon, InputGroupInput } from '@/components/ui/input-group'
import { Skeleton } from '@/components/ui/skeleton'
import { Spinner } from '@/components/ui/spinner'
import { Textarea } from '@/components/ui/textarea'
import { StatusBadge } from '@/components/app/badges'
import { KeyValues } from '@/components/app/data'
import { ErrorState } from '@/components/app/states'
import { DangerAlert, TallDialogContent, WarningAlert } from '@/components/app/surfaces'
import { brand } from '@/lib/brand'
import { EngineError, engine, type ScriptForm } from '@/lib/engine/api'
import type { InstrumentOption, InstrumentOptions, PresetView, ScriptText, StrategyView } from '@/lib/engine/types'
import { fmtDate, fmtDateTime, fmtShortDate } from '@/lib/format'

/** What a refused action says under its dialog: the engine's words and trace id. */
type Refusal = { detail: string; traceId: string | null }

const refusalOf = (error: unknown): Refusal =>
  error instanceof EngineError
    ? { detail: error.problem.detail, traceId: error.problem.trace_id }
    : { detail: error instanceof Error ? error.message : String(error), traceId: null }

function RefusalAlert({ refusal }: { refusal: Refusal }) {
  return (
    <DangerAlert role="alert">
      <CircleXIcon />
      <AlertDescription>
        <span>
          {refusal.detail}
          {refusal.traceId && (
            <span className="text-muted-foreground">
              {' '}
              Trace id <span className="font-mono">{refusal.traceId}</span>
            </span>
          )}
        </span>
      </AlertDescription>
    </DangerAlert>
  )
}

/** A dialog that asks first and says what will happen (standard 17.12); the button names the action, in red. */
export function ConfirmDialog({
  title,
  children,
  note,
  confirm,
  icon,
  onConfirm,
  onCancel,
}: {
  title: string
  children: ReactNode
  note: ReactNode
  confirm: string
  icon: ReactNode
  onConfirm: () => Promise<void>
  onCancel: () => void
}) {
  const [busy, setBusy] = useState(false)
  const [refusal, setRefusal] = useState<Refusal | null>(null)
  const run = async () => {
    setBusy(true)
    setRefusal(null)
    try {
      await onConfirm()
    } catch (error) {
      setRefusal(refusalOf(error))
    } finally {
      setBusy(false)
    }
  }
  return (
    <Dialog open onOpenChange={(open) => !open && !busy && onCancel()}>
      <DialogContent className="sm:max-w-md" showCloseButton={false}>
        <DialogHeader>
          <DialogTitle>{title}</DialogTitle>
          <DialogDescription className="text-foreground">{children}</DialogDescription>
        </DialogHeader>
        <p className="text-muted-foreground">{note}</p>
        {refusal && <RefusalAlert refusal={refusal} />}
        <DialogFooter>
          <Button variant="outline" disabled={busy} onClick={onCancel}>
            Cancel
          </Button>
          <Button variant="destructive" disabled={busy} onClick={() => void run()}>
            {busy ? <Spinner data-icon="inline-start" /> : icon}
            {confirm}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  )
}

/** The instruments that match the search: exact names first, then picked ones, then by name; at most 50. */
export function matchingInstruments(options: InstrumentOption[], search: string): InstrumentOption[] {
  const q = search.trim().toUpperCase()
  const hits = q ? options.filter((o) => o.name.toUpperCase().includes(q) || o.name_in_messages.includes(q)) : options
  const rank = (o: InstrumentOption) => (o.name.toUpperCase() === q || o.name_in_messages === q ? 0 : 1)
  return [...hits]
    .sort((a, b) => rank(a) - rank(b) || Number(b.picked) - Number(a.picked) || a.name.localeCompare(b.name) || a.exchange.localeCompare(b.exchange))
    .slice(0, 50)
}

const optionKey = (o: Pick<InstrumentOption, 'exchange' | 'name'>) => `${o.exchange}:${o.name}`

export type AddAlertProps = {
  strategy: StrategyView
  /** an instrument its messages named without a row, from the row's button or the alert's */
  initialSearch: string
  options?: InstrumentOptions
  optionsError: unknown
  onRetryOptions: () => void
  onAdd: (option: InstrumentOption) => Promise<void>
  onCancel: () => void
}

export function AddAlertDialog({ strategy, initialSearch, options, optionsError, onRetryOptions, onAdd, onCancel }: AddAlertProps) {
  const [search, setSearch] = useState(initialSearch)
  const [picked, setPicked] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)
  const [refusal, setRefusal] = useState<Refusal | null>(null)
  const mapped = useMemo(() => new Set(strategy.rows.map((r) => r.name_in_messages)), [strategy.rows])
  const shown = useMemo(() => matchingInstruments(options?.instruments ?? [], search), [options, search])
  // the instrument the search names exactly is picked for you (a not-mapped row's "Add alert")
  const exact = shown.length > 0 && !mapped.has(shown[0]!.name_in_messages) && (shown[0]!.name_in_messages === search.trim().toUpperCase() || shown[0]!.name.toUpperCase() === search.trim().toUpperCase())
  const choice = options?.instruments.find((o) => optionKey(o) === picked) ?? (picked === null && exact ? shown[0]! : null)

  const add = async () => {
    if (!choice || busy) return
    setBusy(true)
    setRefusal(null)
    try {
      await onAdd(choice)
    } catch (error) {
      setRefusal(refusalOf(error))
    } finally {
      setBusy(false)
    }
  }
  const noList = options && options.list_day === null
  return (
    <Dialog open onOpenChange={(open) => !open && !busy && onCancel()}>
      <TallDialogContent className="sm:max-w-xl" showCloseButton={false}>
        <DialogHeader>
          <DialogTitle>Add an alert to {strategy.name}</DialogTitle>
          <DialogDescription>
            Pick the instrument whose chart the TradingView alert runs on.{' '}
            {options?.list_day && (options.is_today ? 'The list is today’s instrument list.' : `Today’s instrument list is not downloaded yet: this is the list of ${fmtShortDate(options.list_day)}.`)}
          </DialogDescription>
        </DialogHeader>
        <FieldGroup className="gap-3.5">
          <Field>
            {/* the search box takes its name from the list's own label: cmdk gives the box an id of its own */}
            <FieldTitle>Instrument</FieldTitle>
            {!options && !optionsError && <Skeleton className="h-44" />}
            {!options && <ErrorState error={optionsError} what="Could not read the instrument list" onRetry={onRetryOptions} className="w-auto" />}
            {noList && (
              <WarningAlert>
                <TriangleAlertIcon />
                <AlertDescription>No instrument list yet: Market Data downloads it each trading morning. Set up Market Data first.</AlertDescription>
              </WarningAlert>
            )}
            {options && !noList && (
              <Command shouldFilter={false} label="Instrument" className="rounded-lg border bg-card p-0">
                <CommandInput placeholder="Search by name, such as BANKNIFTY" value={search} onValueChange={setSearch} disabled={busy} />
                <CommandList className="max-h-52" aria-label="Instruments">
                  <CommandEmpty>No instrument in the list matches.</CommandEmpty>
                  {shown.map((o) => {
                    const has = mapped.has(o.name_in_messages)
                    const chosen = choice ? optionKey(choice) === optionKey(o) : false
                    // The stock item draws its tick at the far end, where the badge goes: the tick comes first here,
                    // before the name as in the preview, and the stock one is hidden.
                    return (
                      <CommandItem
                        key={optionKey(o)}
                        value={optionKey(o)}
                        disabled={has || busy}
                        data-checked={chosen}
                        onSelect={() => setPicked(optionKey(o))}
                        className="[&>svg:last-child]:hidden"
                      >
                        <CheckIcon aria-hidden className={chosen ? 'text-primary' : 'invisible'} />
                        <span className="font-medium">{o.name}</span>
                        <span className="text-muted-foreground">
                          {o.exchange} F&amp;O · {o.kind}
                        </span>
                        <span className="ml-auto">
                          {has ? (
                            <StatusBadge tone="neutral">Has an alert</StatusBadge>
                          ) : o.picked ? (
                            <StatusBadge tone="success">Picked on Instruments</StatusBadge>
                          ) : (
                            <StatusBadge tone="neutral">Not picked</StatusBadge>
                          )}
                        </span>
                      </CommandItem>
                    )
                  })}
                </CommandList>
              </Command>
            )}
            {options && !noList && (
              <FieldDescription>An instrument not picked can have an alert; its option prices are read only once it is picked, which runs will need (step 5).</FieldDescription>
            )}
          </Field>
          <Field>
            <FieldLabel htmlFor="alert-name-in-messages">Name in messages</FieldLabel>
            <Input id="alert-name-in-messages" className="font-mono" value={choice?.name_in_messages ?? ''} placeholder="Pick an instrument" disabled readOnly />
            <FieldDescription>The script’s Instrument name setting must say exactly this.</FieldDescription>
          </Field>
        </FieldGroup>
        {refusal ? (
          <RefusalAlert refusal={refusal} />
        ) : (
          choice && (
            <Alert>
              <InfoIcon />
              <AlertDescription>
                One alert serves every run of {strategy.name} on {choice.name}. Then make the TradingView alert on {choice.name}’s {strategy.candle_minutes}-minute chart (steps on the
                strategy).
              </AlertDescription>
            </Alert>
          )
        )}
        <DialogFooter>
          <Button variant="outline" disabled={busy} onClick={onCancel}>
            Cancel
          </Button>
          <Button disabled={!choice || busy} onClick={() => void add()}>
            {busy ? <Spinner data-icon="inline-start" /> : <CirclePlusIcon data-icon="inline-start" />}
            Add alert
          </Button>
        </DialogFooter>
      </TallDialogContent>
    </Dialog>
  )
}

/** A script copy keeps at most 1 MB of text (rule E3) and 50 values. */
const MAX_SCRIPT_BYTES = 1_048_576
const MAX_VALUES = 50
const FILE_RE = /\.(pine|txt)$/i

type ValueRow = { name: string; value: string }

/** The values a new copy starts with: the newest copy's, else the plan's for the strategy's preset (rule A5). */
export function startingValues(strategy: StrategyView, presets: PresetView[]): { rows: ValueRow[]; from: string | null } {
  const newest = strategy.copies[0]
  if (newest) return { rows: newest.values.map((v) => ({ ...v })), from: `the last copy (${newest.version})` }
  const preset = presets.find((p) => p.preset === strategy.preset)
  if (preset && preset.values.length > 0) return { rows: preset.values.map((v) => ({ ...v })), from: `the plan’s ${preset.label} values` }
  return { rows: [{ name: '', value: '' }], from: null }
}

export type AddScriptProps = {
  strategy: StrategyView
  presets: PresetView[]
  /** the IST day, "2026-12-15": the copy's date */
  today: string
  onSave: (form: ScriptForm) => Promise<void>
  onCancel: () => void
}

export function AddScriptDialog({ strategy, presets, today, onSave, onCancel }: AddScriptProps) {
  const start = useMemo(() => startingValues(strategy, presets), [strategy, presets])
  const differs = strategy.message_version && !strategy.message_version.matches_newest_copy ? strategy.message_version.version : ''
  const [text, setText] = useState('')
  const [fileName, setFileName] = useState<string | null>(null)
  const [version, setVersion] = useState(differs)
  const [values, setValues] = useState<ValueRow[]>(start.rows)
  const [errors, setErrors] = useState<{ text?: string; version?: string }>({})
  const [refusal, setRefusal] = useState<Refusal | null>(null)
  const [busy, setBusy] = useState(false)
  const fileInput = useRef<HTMLInputElement>(null)

  const chooseFile = async (e: ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0]
    e.target.value = ''
    if (!file) return
    if (!FILE_RE.test(file.name)) return setErrors((x) => ({ ...x, text: 'Choose a .pine or .txt file.' }))
    if (file.size > MAX_SCRIPT_BYTES) return setErrors((x) => ({ ...x, text: 'The script is larger than 1 MB.' }))
    setText(await file.text())
    setFileName(file.name)
    setErrors((x) => ({ ...x, text: undefined }))
  }
  const setValue = (i: number, patch: Partial<ValueRow>) => setValues((rows) => rows.map((r, j) => (j === i ? { ...r, ...patch } : r)))

  const submit = async (e: FormEvent) => {
    e.preventDefault()
    if (busy) return
    const found: { text?: string; version?: string } = {}
    if (!text.trim()) found.text = 'Paste the script or choose its file.'
    else if (new TextEncoder().encode(text).length > MAX_SCRIPT_BYTES) found.text = 'The script is larger than 1 MB.'
    if (!version.trim()) found.version = 'Give the copy a version label, such as 2026-12-14.1.'
    else if (version.trim().length > 32) found.version = 'The version label can have at most 32 characters.'
    setErrors(found)
    if (Object.keys(found).length > 0) return
    setBusy(true)
    setRefusal(null)
    try {
      const kept = values.map((v) => ({ name: v.name.trim(), value: v.value.trim() })).filter((v) => v.name || v.value)
      await onSave({ version: version.trim(), text, file_name: text ? fileName : null, values: kept })
    } catch (error) {
      const r = refusalOf(error)
      if (error instanceof EngineError && error.problem.code === 'strategies.script_holds_secret') setErrors({ text: r.detail })
      else setRefusal(r)
    } finally {
      setBusy(false)
    }
  }

  const filled = values.filter((v) => v.name.trim() || v.value.trim()).length
  return (
    <Dialog open onOpenChange={(open) => !open && !busy && onCancel()}>
      <TallDialogContent className="sm:max-w-2xl" showCloseButton={false}>
        <form onSubmit={(e) => void submit(e)} noValidate className="flex flex-col gap-4">
          <DialogHeader>
            <DialogTitle>Add a script copy to {strategy.name}</DialogTitle>
            <DialogDescription>A dated copy of the script as it runs in TradingView, kept as a record. It is never changed, and {brand.product} never runs or trades on it.</DialogDescription>
          </DialogHeader>
          <FieldGroup className="gap-3.5">
            <Field data-invalid={!!errors.text}>
              <div className="flex items-center gap-2">
                <FieldLabel htmlFor="script-text">Script</FieldLabel>
                {fileName && <span className="truncate font-mono text-muted-foreground">{fileName}</span>}
                <Button type="button" size="sm" variant="outline" className="ml-auto" disabled={busy} onClick={() => fileInput.current?.click()}>
                  <UploadIcon data-icon="inline-start" />
                  Choose file
                </Button>
                <input ref={fileInput} type="file" accept=".pine,.txt" className="hidden" aria-hidden="true" tabIndex={-1} onChange={(e) => void chooseFile(e)} />
              </div>
              <Textarea
                id="script-text"
                className="h-36 resize-none font-mono text-xs"
                spellCheck={false}
                value={text}
                disabled={busy}
                aria-invalid={!!errors.text}
                onChange={(e) => {
                  setText(e.target.value)
                  if (!e.target.value) setFileName(null)
                }}
              />
              {errors.text ? <FieldError>{errors.text}</FieldError> : <FieldDescription>Paste the text or choose a .pine or .txt file, at most 1 MB.</FieldDescription>}
            </Field>
            <div className="grid gap-3.5 sm:grid-cols-2">
              <Field data-invalid={!!errors.version}>
                <FieldLabel htmlFor="script-version">Version label</FieldLabel>
                <Input
                  id="script-version"
                  className="font-mono"
                  placeholder="Such as 2026-12-14.1"
                  autoComplete="off"
                  spellCheck={false}
                  maxLength={32}
                  value={version}
                  disabled={busy}
                  aria-invalid={!!errors.version}
                  onChange={(e) => setVersion(e.target.value)}
                />
                {errors.version ? <FieldError>{errors.version}</FieldError> : <FieldDescription>1 to 32 characters. The script’s messages carry it as script_version.</FieldDescription>}
              </Field>
              <Field>
                <FieldLabel htmlFor="script-saved-on">Saved on</FieldLabel>
                <InputGroup data-disabled="true">
                  <InputGroupAddon>
                    <CalendarDaysIcon />
                  </InputGroupAddon>
                  <InputGroupInput id="script-saved-on" value={`${fmtDate(today)}, today`} disabled readOnly />
                </InputGroup>
              </Field>
            </div>
            <Field>
              <FieldLabel>Values it runs with</FieldLabel>
              <div className="flex flex-col gap-1.5">
                {values.map((v, i) => (
                  <div key={i} className="grid grid-cols-[minmax(0,1fr)_minmax(0,1fr)_auto] items-center gap-1.5">
                    <Input aria-label={`Value ${i + 1}: name`} placeholder="Name, such as Lead factor" maxLength={40} value={v.name} disabled={busy} onChange={(e) => setValue(i, { name: e.target.value })} />
                    <Input aria-label={`Value ${i + 1}: value`} placeholder="Value, such as 1.27" maxLength={120} value={v.value} disabled={busy} onChange={(e) => setValue(i, { value: e.target.value })} />
                    <Button type="button" size="icon-sm" variant="ghost" aria-label={`Remove value ${i + 1}`} disabled={busy} onClick={() => setValues((rows) => rows.filter((_, j) => j !== i))}>
                      <XIcon />
                    </Button>
                  </div>
                ))}
              </div>
              <FieldDescription className="flex flex-wrap items-center gap-x-2">
                <span>
                  {filled} value{filled === 1 ? '' : 's'}
                  {start.from ? `, filled from ${start.from}; change any that differ.` : '.'} Up to {MAX_VALUES}.
                </span>
                <Button type="button" size="sm" variant="ghost" disabled={busy || values.length >= MAX_VALUES} onClick={() => setValues((rows) => [...rows, { name: '', value: '' }])}>
                  <PlusIcon data-icon="inline-start" />
                  Add value
                </Button>
              </FieldDescription>
            </Field>
          </FieldGroup>
          {refusal && <RefusalAlert refusal={refusal} />}
          <DialogFooter>
            <Button type="button" variant="outline" disabled={busy} onClick={onCancel}>
              Cancel
            </Button>
            <Button type="submit" disabled={busy}>
              {busy ? <Spinner data-icon="inline-start" /> : <CheckIcon data-icon="inline-start" />}
              {busy ? 'Saving' : 'Save copy'}
            </Button>
          </DialogFooter>
        </form>
      </TallDialogContent>
    </Dialog>
  )
}

export const scriptKey = (scriptId: string) => ['engine', 'strategy-script', scriptId] as const

/** View script copy: read once (copies never change). */
export function useScriptCopy(scriptId: string) {
  return useQuery({ queryKey: scriptKey(scriptId), queryFn: () => engine.scriptCopy(scriptId), staleTime: Infinity, retry: false })
}

export function ViewScriptDialog({ strategyName, script, error, onRetry, onCopy, onClose }: { strategyName: string; script?: ScriptText; error: unknown; onRetry: () => void; onCopy: (text: string) => void; onClose: () => void }) {
  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <TallDialogContent className="sm:max-w-2xl" showCloseButton={false}>
        <DialogHeader>
          <DialogTitle>
            {strategyName} script copy {script?.version ?? ''}
          </DialogTitle>
          {script && (
            <DialogDescription>
              Saved {fmtDateTime(script.added_at)}
              {script.in_use && ' · in use'}
              {script.file_name && ` · from ${script.file_name}`} · read-only
            </DialogDescription>
          )}
        </DialogHeader>
        {!script && !error && <Skeleton className="h-60" />}
        {!script && <ErrorState error={error} what="Could not read the script copy" onRetry={onRetry} className="w-auto" />}
        {script && (
          <>
            <pre className="max-h-80 overflow-auto rounded-lg bg-muted px-3 py-2.5 font-mono text-xs/relaxed whitespace-pre">{script.text}</pre>
            <div className="font-medium">Values it runs with</div>
            {script.values.length ? <KeyValues className="px-0" rows={script.values.map((v) => ({ name: v.name, value: v.value }))} /> : <p className="text-muted-foreground">None kept.</p>}
          </>
        )}
        <DialogFooter>
          <Button variant="outline" disabled={!script} onClick={() => script && onCopy(script.text)}>
            <CopyIcon data-icon="inline-start" />
            Copy text
          </Button>
          <Button onClick={onClose}>Close</Button>
        </DialogFooter>
      </TallDialogContent>
    </Dialog>
  )
}
