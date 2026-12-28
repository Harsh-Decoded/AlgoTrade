// A strategy run's settings in the plan's order with its defaults (plan p.23; brief ALG-8 A2-A10; approved previews of
// New strategy run and Modify): label, client account, mode, quantity, max loss, the start setting, the missing-signal
// times, strategy, overnight hedge, roll time, instrument. New strategy run and Modify share these fields; Modify locks
// the client account, the strategy and the instrument (rule F2). Each field is checked when it is left and again on
// Start run; the engine checks everything again and answers next to the field. Mode Live (brief ALG-9 B1, B3, B9;
// approved preview docs/design/screens/live-trading/2026-12-17_v2_switch_and_new_strategy_run_preview.html) is offered
// once live trading is on: a run going live starts with 1 lot, and its Live orders section says how its orders go.
import { useRef, type ReactNode } from 'react'
import { ClockIcon, LockIcon, UsersIcon } from 'lucide-react'
import { Field, FieldDescription, FieldError, FieldLabel } from '@/components/ui/field'
import { InputGroup, InputGroupAddon, InputGroupInput } from '@/components/ui/input-group'
import { NativeSelect, NativeSelectOption } from '@/components/ui/native-select'
import { LIVE_PRESSED } from '@/components/app/badges'
import { Segmented } from '@/components/app/segmented'
import { lastTryRoom, lotsWords } from '@/components/app/runWords'
import { MAX_WATCH_SECS, durationWords, parseDuration } from '@/components/app/strategyWords'
import type { AccountView, Exchange, LiveOrdersView, RunCard, RunForm, StartSetting, StrategyView, TradingMode } from '@/lib/engine/types'
import { fmtInt } from '@/lib/format'
import { cn } from '@/lib/utils'

/** The form as typed: numbers and times as text, the instrument as "NSE:NIFTY". */
export type RunValues = {
  label: string
  accountId: string
  lots: string
  maxLoss: string
  startSetting: StartSetting
  alertAfter: string
  squareOffAfter: string
  strategyId: string
  hedgeOn: boolean
  hedgeDistance: string
  hedgeBuyAt: string
  hedgeSellAt: string
  rollAt: string
  instrument: string
  mode: TradingMode
  /** Live orders (brief ALG-9 B9): read for a live run only */
  liveOrderType: 'limit' | 'market'
  liveLimitRoom: string
  liveRetryAfter: string
  liveRetriesAtBest: string
}

export type RunField =
  | 'label'
  | 'account_id'
  | 'lots'
  | 'max_loss'
  | 'start_setting'
  | 'alert_after_secs'
  | 'square_off_after_secs'
  | 'strategy_id'
  | 'hedge_distance'
  | 'hedge_buy_at'
  | 'hedge_sell_at'
  | 'roll_at'
  | 'instrument'
  | 'mode'
  | 'live_order_type'
  | 'live_limit_room'
  | 'live_retry_after_secs'
  | 'live_retries_at_best'

export type RunErrors = Partial<Record<RunField, string>>

/** The plan's defaults (p.23): hedge on, 3% from spot, bought 15:15, sold 09:16; roll 13:30; enter at once. */
export const PLAN_DEFAULTS = { startSetting: 'enter_at_once', hedgeOn: true, hedgeDistance: '3.0', hedgeBuyAt: '15:15', hedgeSellAt: '09:16', rollAt: '13:30' } as const

/** The live orders' defaults (brief ALG-9 PICK 115): Limit with 1% room, retried after 10 s once at the best price. */
export const LIVE_DEFAULTS = { liveOrderType: 'limit', liveLimitRoom: '1.0', liveRetryAfter: '10', liveRetriesAtBest: '1' } as const

/** A run's live orders as the form shows them: the room with one decimal place, like the hedge distance. */
export function liveValuesOf(orders: LiveOrdersView): Pick<RunValues, 'liveOrderType' | 'liveLimitRoom' | 'liveRetryAfter' | 'liveRetriesAtBest'> {
  return {
    liveOrderType: orders.order_type,
    liveLimitRoom: Number(orders.limit_room_percent).toFixed(1),
    liveRetryAfter: String(orders.retry_after_secs),
    liveRetriesAtBest: String(orders.retries_at_best),
  }
}

export const instrumentKey = (exchange: string, name: string) => `${exchange}:${name}`

/** The instrument key's exchange and name: "NSE:NIFTY" → ["NSE", "NIFTY"]. */
export function splitInstrument(key: string): [string, string] {
  const at = key.indexOf(':')
  return at < 0 ? ['', ''] : [key.slice(0, at), key.slice(at + 1)]
}

/** A run's settings as the form shows them: for Modify, and for Start a copy (with a new label). */
export function valuesOf(card: RunCard): RunValues {
  const s = card.settings
  return {
    label: card.label,
    accountId: card.account_id,
    lots: String(card.lots),
    maxLoss: s.max_loss === null ? '' : fmtInt(Number(s.max_loss.split('.')[0])),
    startSetting: s.start_setting,
    alertAfter: durationWords(s.alert_after_secs),
    squareOffAfter: durationWords(s.square_off_after_secs),
    strategyId: card.strategy_id,
    hedgeOn: s.hedge_on,
    hedgeDistance: s.hedge_distance.includes('.') ? s.hedge_distance : `${s.hedge_distance}.0`,
    hedgeBuyAt: s.hedge_buy_at,
    hedgeSellAt: s.hedge_sell_at,
    rollAt: s.roll_at,
    instrument: instrumentKey(card.exchange, card.instrument),
    mode: card.mode,
    ...liveValuesOf(s.live_orders),
  }
}

/** A whole number as typed, or -1, which the engine refuses next to its field. */
const wholeOr = (text: string) => (/^\d+$/.test(text.trim()) ? Number(text.trim()) : -1)

/**
 * What the engine is sent: the numbers as typed (it answers a wrong one next to its field); -1 for a time it cannot read;
 * no id (null) for a client account or strategy not chosen yet, so the panel says what to choose.
 */
export function toForm(v: RunValues): RunForm {
  const [exchange, instrument] = splitInstrument(v.instrument)
  return {
    label: v.label.trim(),
    strategy_id: v.strategyId || null,
    exchange,
    instrument,
    account_id: v.accountId || null,
    lots: v.lots.trim(),
    max_loss: v.maxLoss.trim(),
    start_setting: v.startSetting,
    alert_after_secs: parseDuration(v.alertAfter) ?? -1,
    square_off_after_secs: parseDuration(v.squareOffAfter) ?? -1,
    hedge_on: v.hedgeOn,
    hedge_distance: v.hedgeDistance.trim(),
    hedge_buy_at: v.hedgeBuyAt.trim(),
    hedge_sell_at: v.hedgeSellAt.trim(),
    roll_at: v.rollAt.trim(),
    mode: v.mode,
    live_order_type: v.liveOrderType,
    live_limit_room: v.liveLimitRoom.trim().replace(/\s*%$/, ''),
    live_retry_after_secs: wholeOr(v.liveRetryAfter),
    live_retries_at_best: wholeOr(v.liveRetriesAtBest),
  }
}

const TIME_RE = /^([01]\d|2[0-3]):([0-5]\d)$/
const minuteOf = (text: string) => {
  const m = TIME_RE.exec(text.trim())
  return m ? Number(m[1]) * 60 + Number(m[2]) : null
}
/** 09:16 and 15:29: a timed action falls inside the session (rule A8). */
const FIRST_MINUTE = 9 * 60 + 16
const LAST_MINUTE = 15 * 60 + 29
const LABEL_RE = /^[A-Za-z0-9 #\-_.]+$/

/**
 * The checks the window can make before asking the engine (rules A4-A10, PICK 1-6), each next to its field; the engine
 * makes them all again. `candle` is the strategy's candle length in minutes, for the missing-signal limits.
 */
export function checkValues(v: RunValues, candle: number | null): RunErrors {
  const errors: RunErrors = {}
  const label = v.label.trim()
  if (!label) errors.label = 'Type a label.'
  else if (label.length > 40) errors.label = 'Use at most 40 characters.'
  else if (!LABEL_RE.test(label)) errors.label = 'Use letters, digits, spaces and # - _ . only.'
  if (!v.accountId) errors.account_id = 'Choose a client account.'
  if (!v.strategyId) errors.strategy_id = 'Choose a strategy.'
  if (!v.instrument) errors.instrument = 'Choose an instrument.'
  const lots = v.lots.trim().replaceAll(',', '')
  if (!/^\d+$/.test(lots) || Number(lots) < 1 || Number(lots) > 1000) errors.lots = 'Use a whole number of lots from 1 to 1,000.'
  const maxLoss = v.maxLoss.trim().replaceAll(',', '')
  if (maxLoss && (!/^\d+$/.test(maxLoss) || Number(maxLoss) < 1)) errors.max_loss = 'Leave it empty for no limit, or type whole rupees above zero.'
  const alert = parseDuration(v.alertAfter)
  const square = parseDuration(v.squareOffAfter)
  const candleSecs = (candle ?? 0) * 60
  if (alert === null) errors.alert_after_secs = 'Such as 1 min 30 s.'
  else if (alert > MAX_WATCH_SECS) errors.alert_after_secs = `At most ${durationWords(MAX_WATCH_SECS)}.`
  else if (alert <= candleSecs) errors.alert_after_secs = `More than one candle (${durationWords(candleSecs)}), at most ${durationWords(MAX_WATCH_SECS)}.`
  if (square === null) errors.square_off_after_secs = 'Such as 5 min.'
  else if (square > MAX_WATCH_SECS) errors.square_off_after_secs = `At most ${durationWords(MAX_WATCH_SECS)}.`
  else if (alert !== null && square <= alert) errors.square_off_after_secs = 'Later than the missing-signal alert.'
  const distanceText = v.hedgeDistance.trim().replace(/\s*%$/, '')
  const distance = Number(distanceText)
  if (!/^\d+(\.\d)?0*$/.test(distanceText) || distance < 0.5 || distance > 10) errors.hedge_distance = 'Use 0.5% to 10%, with at most one decimal place.'
  const minute = (text: string) => {
    const m = minuteOf(text)
    return m !== null && m >= FIRST_MINUTE && m <= LAST_MINUTE ? m : null
  }
  const TIMED = 'Use a whole minute from 09:16 to 15:29 IST.'
  const buy = minute(v.hedgeBuyAt)
  const sell = minute(v.hedgeSellAt)
  if (buy === null) errors.hedge_buy_at = TIMED
  if (sell === null) errors.hedge_sell_at = TIMED
  if (minute(v.rollAt) === null) errors.roll_at = TIMED
  if (buy !== null && sell !== null && buy <= sell) errors.hedge_buy_at = 'The hedge buy time must be later than its sell time.'
  if (v.mode === 'live') Object.assign(errors, checkLiveOrders(v))
  return errors
}

/** Brief ALG-9 B9 (PICK 115), in the engine's words: the room 0% to 5%, the wait 5 to 60 s, 0 to 5 tries at the best. */
function checkLiveOrders(v: RunValues): RunErrors {
  const errors: RunErrors = {}
  const room = v.liveLimitRoom.trim().replace(/\s*%$/, '')
  if (!/^\d+(\.\d)?0*$/.test(room) || Number(room) > 5) errors.live_limit_room = 'Use 0% to 5%, with at most one decimal place.'
  const wait = wholeOr(v.liveRetryAfter)
  if (wait < 5 || wait > 60) errors.live_retry_after_secs = 'Use a whole number of seconds from 5 to 60.'
  const tries = wholeOr(v.liveRetriesAtBest)
  if (tries < 0 || tries > 5) errors.live_retries_at_best = 'Use a whole number from 0 to 5.'
  return errors
}

const roomOf = (v: RunValues) => Number(v.liveLimitRoom.trim().replace(/\s*%$/, ''))
/** The last try's room for the form's words: "2%" (brief ALG-23 L2 to L4). */
const lastRoomOf = (v: RunValues) => `${lastTryRoom(v.liveOrderType, roomOf(v))}%`
const timesWord = (n: number) => (n === 1 ? 'once' : `${n} times`)

/**
 * How a run's live orders go, for Start LIVE run's Orders row (brief ALG-9 B9): "Limit, up to 1% from the best price ·
 * not filled in 10 s: again at the new best price (1 time), then once more up to 2% from it · NRML, for the day".
 */
export function liveOrdersStartWords(v: RunValues): string {
  const wait = `not filled in ${wholeOr(v.liveRetryAfter)} s`
  const last = lastRoomOf(v)
  if (v.liveOrderType === 'market') return `Market, sent as a limit up to ${last} from the best price · ${wait}: once more the same way · NRML, for the day`
  const room = roomOf(v)
  const limit = room === 0 ? 'Limit at the best price' : `Limit, up to ${room}% from the best price`
  const tries = wholeOr(v.liveRetriesAtBest)
  const then = tries === 0 ? `once more, up to ${last} from the new best price` : `again at the new best price (${tries} ${tries === 1 ? 'time' : 'times'}), then once more up to ${last} from it`
  return `${limit} · ${wait}: ${then} · NRML, for the day`
}

/** The same in Modify's save step: "Limit, 1% room · not filled in 10 s: again at the new best price once, then
 * once more with 2% room". */
export function liveOrdersChangeWords(v: RunValues): string {
  const wait = `not filled in ${wholeOr(v.liveRetryAfter)} s`
  const last = lastRoomOf(v)
  if (v.liveOrderType === 'market') return `Market (limit with ${last} room) · ${wait}: once more`
  const room = roomOf(v)
  const limit = room === 0 ? 'Limit at the best price' : `Limit, ${room}% room`
  const tries = wholeOr(v.liveRetriesAtBest)
  const then = tries === 0 ? `once more with ${last} room` : `again at the new best price ${timesWord(tries)}, then once more with ${last} room`
  return `${limit} · ${wait}: ${then}`
}

/** One setting Modify changes, in words: "Quantity: 77 lots (5,005 units) → 60 lots (3,900 units)"; `before` is null for
 * one the run did not have (its live orders, going Live). */
export type SettingChange = { name: string; before: string | null; after: string }

const digits = (text: string) => text.trim().replaceAll(',', '').replace(/^₹/, '')
const rupeesWords = (text: string) => (digits(text) ? `₹${fmtInt(Number(digits(text)))}` : 'no limit')
const distanceWords = (text: string) => `${Number(text.trim().replace(/\s*%$/, '')).toFixed(1)}%`
const onOff = (on: boolean) => (on ? 'On' : 'Off')

/**
 * What Modify changes (rule F2), before and after, in the form's order; nothing for a value typed differently but the
 * same ("1:30" and "1 min 30 s"). `lotSize` turns lots into units; the values have passed checkValues.
 */
export function changesOf(before: RunValues, after: RunValues, lotSize: number | null, strategyName: string): SettingChange[] {
  const out: SettingChange[] = []
  const add = (name: string, a: string, b: string) => a !== b && out.push({ name, before: a, after: b })
  const lots = (v: RunValues) => {
    const n = Number(digits(v.lots))
    return `${fmtInt(n)} ${n === 1 ? 'lot' : 'lots'}${lotSize ? ` (${fmtInt(n * lotSize)} units)` : ''}`
  }
  const duration = (text: string) => durationWords(parseDuration(text) ?? 0)
  const modeWord = (m: TradingMode) => (m === 'live' ? 'Live' : 'Paper')
  add('Label', before.label.trim(), after.label.trim())
  add('Mode', modeWord(before.mode), modeWord(after.mode))
  add('Quantity', lots(before), lots(after))
  add('Max loss', rupeesWords(before.maxLoss), rupeesWords(after.maxLoss))
  const start = (s: StartSetting) => (s === 'enter_at_once' ? 'On: enter at once' : 'Off')
  add(`If ${strategyName} is already Long or Short at start`, start(before.startSetting), start(after.startSetting))
  add('Missing-signal alert after', duration(before.alertAfter), duration(after.alertAfter))
  add('Square off if still missing after', duration(before.squareOffAfter), duration(after.squareOffAfter))
  add('Overnight hedge', onOff(before.hedgeOn), onOff(after.hedgeOn))
  if (after.hedgeOn) {
    add('Distance from spot', distanceWords(before.hedgeDistance), distanceWords(after.hedgeDistance))
    add('Hedge bought at', before.hedgeBuyAt.trim(), after.hedgeBuyAt.trim())
    add('Hedge sold at', before.hedgeSellAt.trim(), after.hedgeSellAt.trim())
  }
  add('Roll time on expiry day', before.rollAt.trim(), after.rollAt.trim())
  if (after.mode === 'live') {
    const next = liveOrdersChangeWords(after)
    if (before.mode !== 'live') out.push({ name: 'Live orders', before: null, after: next })
    else add('Live orders', liveOrdersChangeWords(before), next)
  }
  return out
}

/** The engine's field names, as the form's. */
export function errorsFromEngine(fields: Record<string, string> | undefined): RunErrors {
  const out: RunErrors = {}
  for (const [name, message] of Object.entries(fields ?? {})) {
    if (name === 'exchange') out.instrument = message
    else out[name as RunField] = message
  }
  return out
}

export type FieldOptions = {
  accounts: AccountView[]
  strategies: StrategyView[]
  /** the picked instruments (Instruments screen) */
  instruments: { exchange: Exchange; name: string }[]
  /** "NIFTY lot size today: 65" */
  lotSize: number | null
}

function TextField({
  id,
  label,
  value,
  onChange,
  onBlur,
  error,
  hint,
  mono = false,
  icon,
  end,
  disabled,
  placeholder,
}: {
  id: string
  label: string
  value: string
  onChange: (v: string) => void
  onBlur: () => void
  error?: string
  hint?: ReactNode
  mono?: boolean
  icon?: ReactNode
  end?: ReactNode
  disabled?: boolean
  placeholder?: string
}) {
  return (
    <Field data-invalid={!!error}>
      <FieldLabel htmlFor={id}>{label}</FieldLabel>
      <InputGroup>
        {icon && <InputGroupAddon>{icon}</InputGroupAddon>}
        <InputGroupInput
          id={id}
          className={cn(mono && 'font-mono')}
          value={value}
          placeholder={placeholder}
          autoComplete="off"
          spellCheck={false}
          disabled={disabled}
          aria-invalid={!!error}
          onChange={(e) => onChange(e.target.value)}
          onBlur={onBlur}
        />
        {end && <InputGroupAddon align="inline-end">{end}</InputGroupAddon>}
      </InputGroup>
      {error ? <FieldError>{error}</FieldError> : hint && <FieldDescription>{hint}</FieldDescription>}
    </Field>
  )
}

function Locked({ id, label, value, hint, end, mono = false }: { id: string; label: string; value: string; hint?: string; end?: ReactNode; mono?: boolean }) {
  return (
    <Field>
      <FieldLabel htmlFor={id}>{label}</FieldLabel>
      <InputGroup data-disabled="true">
        <InputGroupAddon>
          <LockIcon />
        </InputGroupAddon>
        <InputGroupInput id={id} className={cn(mono && 'font-mono')} value={value} disabled readOnly />
        {end && <InputGroupAddon align="inline-end">{end}</InputGroupAddon>}
      </InputGroup>
      {hint && <FieldDescription>{hint}</FieldDescription>}
    </Field>
  )
}

/** Live orders (brief ALG-9 B9, C4, C6; the owner's Q-22 answer): shown for a live run, with the defaults of PICK 115. */
function LiveOrdersFields({ values, set, errors, onLeave, busy }: { values: RunValues; set: (change: Partial<RunValues>) => void; errors: RunErrors; onLeave: (field: RunField) => void; busy: boolean }) {
  const market = values.liveOrderType === 'market'
  const last = lastRoomOf(values)
  return (
    <section aria-label="Live orders" className="flex flex-col gap-2.5 rounded-lg border px-3 pt-2.5 pb-3">
      <h3 className="font-medium">Live orders · each leg NRML, for the day</h3>
      <div className="grid gap-x-4 gap-y-3.5 md:grid-cols-4">
        <Field>
          <FieldLabel>Order type</FieldLabel>
          <Segmented<'limit' | 'market'>
            label="Order type"
            value={values.liveOrderType}
            options={[
              { value: 'limit', label: 'Limit' },
              { value: 'market', label: 'Market' },
            ]}
            onChange={(liveOrderType) => set({ liveOrderType })}
          />
          <FieldDescription>{market ? `Sent as a limit with ${last} room: NSE takes no market orders from apps` : 'Capped at the best price plus the room'}</FieldDescription>
        </Field>
        <TextField
          id="run-live-room"
          label="Limit room"
          value={values.liveLimitRoom}
          mono
          disabled={busy || market}
          error={errors.live_limit_room}
          end={<span className="text-muted-foreground">%</span>}
          hint={market ? 'Limit only' : '0 to 5%; 0% = the best price'}
          onChange={(liveLimitRoom) => set({ liveLimitRoom })}
          onBlur={() => onLeave('live_limit_room')}
        />
        <TextField
          id="run-live-retry-after"
          label="Retry after"
          value={values.liveRetryAfter}
          mono
          disabled={busy}
          error={errors.live_retry_after_secs}
          end={<span className="text-muted-foreground">s</span>}
          hint="Not filled by then: cancelled and sent again (5 to 60 s)"
          onChange={(liveRetryAfter) => set({ liveRetryAfter })}
          onBlur={() => onLeave('live_retry_after_secs')}
        />
        <TextField
          id="run-live-retries"
          label="Retries at best price"
          value={values.liveRetriesAtBest}
          mono
          disabled={busy || market}
          error={errors.live_retries_at_best}
          hint={market ? `Limit only: a Market run tries once more with ${last} room` : `Then one last limit with ${last} room for what is missing (0 to 5)`}
          onChange={(liveRetriesAtBest) => set({ liveRetriesAtBest })}
          onBlur={() => onLeave('live_retries_at_best')}
        />
      </div>
    </section>
  )
}

/** The settings fields. `locked` is Modify: the client account, the strategy and the instrument stay (rule F2). */
export function RunFields({
  values,
  set,
  errors,
  onLeave,
  options,
  locked = null,
  was = null,
  busy = false,
  labelHint,
  timesFrom,
  liveSwitchOn = false,
}: {
  values: RunValues
  set: (change: Partial<RunValues>) => void
  errors: RunErrors
  /** a field was left: check it */
  onLeave: (field: RunField) => void
  options: FieldOptions
  /** Modify: the run's names of what cannot change */
  locked?: { account: string; strategy: string; instrument: string } | null
  /** Modify: the run's settings before, for "Was 77 lots" */
  was?: RunCard | null
  busy?: boolean
  labelHint?: string
  /** "From ADC TF": the missing-signal times came from the strategy */
  timesFrom?: string | null
  /** live trading is on in the header: Mode offers Live (brief ALG-9 B1) */
  liveSwitchOn?: boolean
}) {
  const [exchange, name] = splitInstrument(values.instrument)
  // B3: a run going live starts with 1 lot; going back to paper gives the quantity typed before
  const lotsBeforeLive = useRef<string | null>(null)
  const goingLive = values.mode === 'live' && (!was || was.mode === 'paper')
  const accountName = locked?.account ?? options.accounts.find((a) => a.account_id === values.accountId)?.name ?? 'this client account'
  const setMode = (mode: TradingMode) => {
    if (mode === values.mode) return
    if (mode === 'live' && (!was || was.mode === 'paper')) {
      lotsBeforeLive.current = values.lots
      set({ mode, lots: '1' })
    } else if (mode === 'paper' && lotsBeforeLive.current !== null) {
      set({ mode, lots: lotsBeforeLive.current })
      lotsBeforeLive.current = null
    } else set({ mode })
  }
  const modeHint =
    values.mode === 'live'
      ? was?.mode === 'paper'
        ? `Was Paper. Real orders at the broker for ${accountName}`
        : was
          ? `Real orders at the broker for ${accountName}`
          : 'Real orders at the broker for this client account'
      : was?.mode === 'live'
        ? 'Was Live. Orders then fill in the paper ledger'
        : liveSwitchOn
          ? undefined
          : 'Live: turn on live trading in the header first'
  // Live can be picked while the switch is on; a run already live (Modify) keeps it
  const liveOffered = liveSwitchOn || values.mode === 'live'
  const lots = Number(values.lots.trim().replaceAll(',', ''))
  const units = options.lotSize && Number.isInteger(lots) && lots > 0 ? lots * options.lotSize : null
  const strategy = options.strategies.find((s) => s.strategy_id === values.strategyId) ?? null
  const strategyName = strategy?.name ?? locked?.strategy ?? 'the strategy'
  const hasRow = (s: StrategyView) => s.rows.some((r) => r.exchange === exchange && r.instrument === name)
  const strategies = options.strategies.filter((s) => !s.retired_at && (hasRow(s) || s.strategy_id === values.strategyId))
  return (
    <div className="flex flex-col gap-4">
      <div className="grid gap-x-4 gap-y-3.5 md:grid-cols-3">
        <TextField id="run-label" label="Label" value={values.label} disabled={busy} error={errors.label} hint={labelHint} onChange={(label) => set({ label })} onBlur={() => onLeave('label')} />
        {locked ? (
          <Locked id="run-account" label="Client account" value={locked.account} />
        ) : (
          <Field data-invalid={!!errors.account_id}>
            <FieldLabel htmlFor="run-account">Client account</FieldLabel>
            <InputGroup>
              <InputGroupAddon>
                <UsersIcon />
              </InputGroupAddon>
              <NativeSelect id="run-account" className="w-full border-0 shadow-none" value={values.accountId} disabled={busy} onChange={(e) => set({ accountId: e.target.value })}>
                {options.accounts.length === 0 && <NativeSelectOption value="">No client account</NativeSelectOption>}
                {options.accounts.map((a) => (
                  <NativeSelectOption key={a.account_id} value={a.account_id}>
                    {a.name}
                  </NativeSelectOption>
                ))}
              </NativeSelect>
            </InputGroup>
            {errors.account_id && <FieldError>{errors.account_id}</FieldError>}
          </Field>
        )}
        <Field data-invalid={!!errors.mode}>
          <FieldLabel>Mode</FieldLabel>
          <Segmented<TradingMode>
            label="Mode"
            value={values.mode}
            options={[
              { value: 'paper', label: 'Paper' },
              { value: 'live', label: 'Live', disabled: busy || !liveOffered, title: liveOffered ? undefined : 'Turn on live trading in the header first', className: LIVE_PRESSED },
            ]}
            onChange={setMode}
          />
          {errors.mode ? <FieldError>{errors.mode}</FieldError> : modeHint && <FieldDescription>{modeHint}</FieldDescription>}
        </Field>
      </div>
      {locked && (
        <div className="grid gap-x-4 gap-y-3.5 md:grid-cols-3">
          <Locked id="run-strategy" label="Strategy" value={locked.strategy} />
          <Locked id="run-instrument" label="Instrument" value={locked.instrument} />
          <span />
        </div>
      )}
      <div className="grid gap-x-4 gap-y-3.5 md:grid-cols-3">
        {goingLive ? (
          <Locked
            id="run-lots"
            label="Quantity"
            value="1"
            mono
            end={<span className="text-muted-foreground">{options.lotSize ? `lot = ${fmtInt(options.lotSize)} units` : 'lot'}</span>}
            hint={was ? `Was ${lotsWords(was.lots, was.units)}. Live starts with 1 lot` : 'Live starts with 1 lot (plan p.27); raise it with Modify once it runs'}
          />
        ) : (
          <TextField
            id="run-lots"
            label="Quantity"
            value={values.lots}
            mono
            disabled={busy}
            error={errors.lots}
            end={<span className="text-muted-foreground">{units === null ? 'lots' : `lots = ${fmtInt(units)} units`}</span>}
            hint={was ? `Was ${lotsWords(was.lots, was.units)}` : options.lotSize ? `${name} lot size today: ${options.lotSize}` : 'Whole lots from 1 to 1,000'}
            onChange={(lots) => set({ lots })}
            onBlur={() => onLeave('lots')}
          />
        )}
        <TextField
          id="run-max-loss"
          label="Max loss"
          value={values.maxLoss}
          mono
          disabled={busy}
          error={errors.max_loss}
          end={<span className="text-muted-foreground">₹</span>}
          hint={was ? `Empty: no limit. Was ${was.settings.max_loss === null ? 'no limit' : `₹${fmtInt(Number(was.settings.max_loss.split('.')[0]))}`}` : 'Optional: empty means no limit'}
          onChange={(maxLoss) => set({ maxLoss })}
          onBlur={() => onLeave('max_loss')}
        />
        <Field>
          <FieldLabel>If {strategyName} is already Long or Short at start</FieldLabel>
          <Segmented<StartSetting>
            label="Start setting"
            value={values.startSetting}
            options={[
              { value: 'enter_at_once', label: 'On: enter at once' },
              { value: 'wait_for_new_side', label: 'Off' },
            ]}
            onChange={(startSetting) => set({ startSetting })}
          />
          {values.startSetting === 'wait_for_new_side' && <FieldDescription>Waits for a side that begins after the start</FieldDescription>}
        </Field>
      </div>
      {values.mode === 'live' && <LiveOrdersFields values={values} set={set} errors={errors} onLeave={onLeave} busy={busy} />}
      <div className="grid gap-x-4 gap-y-3.5 md:grid-cols-3">
        <TextField
          id="run-alert-after"
          label="Missing-signal alert after"
          value={values.alertAfter}
          mono
          disabled={busy}
          error={errors.alert_after_secs}
          hint={timesFrom ? `From ${timesFrom}` : undefined}
          onChange={(alertAfter) => set({ alertAfter })}
          onBlur={() => onLeave('alert_after_secs')}
        />
        <TextField
          id="run-square-off-after"
          label="Square off if still missing after"
          value={values.squareOffAfter}
          mono
          disabled={busy}
          error={errors.square_off_after_secs}
          hint={timesFrom ? `From ${timesFrom}` : undefined}
          onChange={(squareOffAfter) => set({ squareOffAfter })}
          onBlur={() => onLeave('square_off_after_secs')}
        />
        {locked ? (
          <span />
        ) : (
          <Field data-invalid={!!errors.strategy_id}>
            <FieldLabel htmlFor="run-strategy">Strategy</FieldLabel>
            <NativeSelect id="run-strategy" className="w-full" value={values.strategyId} disabled={busy} aria-invalid={!!errors.strategy_id} onChange={(e) => set({ strategyId: e.target.value })}>
              {strategies.length === 0 && <NativeSelectOption value="">No strategy has an alert row for {name || 'it'}</NativeSelectOption>}
              {strategies.map((s) => (
                <NativeSelectOption key={s.strategy_id} value={s.strategy_id}>
                  {s.name}
                  {s.development ? ' (development)' : ''}
                </NativeSelectOption>
              ))}
            </NativeSelect>
            {errors.strategy_id ? <FieldError>{errors.strategy_id}</FieldError> : <FieldDescription>Active strategies with an alert row for {name || 'the instrument'}</FieldDescription>}
          </Field>
        )}
      </div>
      <div className="grid gap-x-4 gap-y-3.5 md:grid-cols-4">
        <Field>
          <FieldLabel>Overnight hedge</FieldLabel>
          <Segmented
            label="Overnight hedge"
            value={values.hedgeOn ? 'on' : 'off'}
            options={[
              { value: 'on', label: 'On' },
              { value: 'off', label: 'Off' },
            ]}
            onChange={(v) => set({ hedgeOn: v === 'on' })}
          />
        </Field>
        <TextField
          id="run-hedge-distance"
          label="Distance from spot"
          value={values.hedgeDistance}
          mono
          disabled={busy || !values.hedgeOn}
          error={errors.hedge_distance}
          end={<span className="text-muted-foreground">%</span>}
          onChange={(hedgeDistance) => set({ hedgeDistance })}
          onBlur={() => onLeave('hedge_distance')}
        />
        <TextField
          id="run-hedge-buy"
          label="Hedge bought at"
          value={values.hedgeBuyAt}
          mono
          icon={<ClockIcon />}
          disabled={busy || !values.hedgeOn}
          error={errors.hedge_buy_at}
          onChange={(hedgeBuyAt) => set({ hedgeBuyAt })}
          onBlur={() => onLeave('hedge_buy_at')}
        />
        <TextField
          id="run-hedge-sell"
          label="Hedge sold at"
          value={values.hedgeSellAt}
          mono
          icon={<ClockIcon />}
          disabled={busy || !values.hedgeOn}
          error={errors.hedge_sell_at}
          onChange={(hedgeSellAt) => set({ hedgeSellAt })}
          onBlur={() => onLeave('hedge_sell_at')}
        />
      </div>
      <div className="grid gap-x-4 gap-y-3.5 md:grid-cols-3">
        <TextField
          id="run-roll"
          label="Roll time on expiry day"
          value={values.rollAt}
          mono
          icon={<ClockIcon />}
          disabled={busy}
          error={errors.roll_at}
          onChange={(rollAt) => set({ rollAt })}
          onBlur={() => onLeave('roll_at')}
        />
        {!locked && (
          <Field data-invalid={!!errors.instrument}>
            <FieldLabel htmlFor="run-instrument">Instrument</FieldLabel>
            <NativeSelect id="run-instrument" className="w-full" value={values.instrument} disabled={busy} aria-invalid={!!errors.instrument} onChange={(e) => set({ instrument: e.target.value })}>
              {options.instruments.length === 0 && <NativeSelectOption value="">None picked yet</NativeSelectOption>}
              {options.instruments.map((i) => (
                <NativeSelectOption key={instrumentKey(i.exchange, i.name)} value={instrumentKey(i.exchange, i.name)}>
                  {i.name}
                  {options.instruments.filter((o) => o.name === i.name).length > 1 ? ` (${i.exchange})` : ''}
                </NativeSelectOption>
              ))}
            </NativeSelect>
            {errors.instrument ? <FieldError>{errors.instrument}</FieldError> : <FieldDescription>Instruments picked on the Instruments screen</FieldDescription>}
          </Field>
        )}
      </div>
    </div>
  )
}
