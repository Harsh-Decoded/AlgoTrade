// New strategy run (brief ALG-8 A1-A12, PICK 38; approved preview docs/design/screens/new-strategy-run): the settings in
// the plan's order with its defaults (p.23), and beside them what the run will do and what it waits for, worked out by
// the engine from today's list and prices as the form changes. Each field is checked when it is left and again on
// Start run…, which asks first with a summary; Running strategies then opens with the new run picked. "Start a copy"
// opens this page from a stopped run ("/new-run?copy=…"), filled from it with a new label.
import { useEffect, useState } from 'react'
import { useQuery } from '@tanstack/react-query'
import { useLocation, useNavigate } from '@tanstack/react-router'
import { PlayIcon, WalletIcon } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { Card, CardAction, CardContent, CardDescription, CardFooter, CardHeader, CardTitle } from '@/components/ui/card'
import { Skeleton } from '@/components/ui/skeleton'
import { AskDialog } from '@/components/app/ask'
import { ModeBadge } from '@/components/app/badges'
import { CheckList } from '@/components/app/checklist'
import { KeyValues } from '@/components/app/data'
import {
  PLAN_DEFAULTS,
  RunFields,
  checkValues,
  errorsFromEngine,
  instrumentKey,
  splitInstrument,
  toForm,
  valuesOf,
  type FieldOptions,
  type RunErrors,
  type RunField,
  type RunValues,
} from '@/components/app/runFields'
import { durationWords } from '@/components/app/strategyWords'
import { ErrorState } from '@/components/app/states'
import { useDebounced } from '@/hooks/use-debounced'
import { failed } from '@/lib/accountDialog'
import { linkedAccounts, useAccounts, usePickedAccount } from '@/lib/engine/accounts'
import { EngineError, engine } from '@/lib/engine/api'
import { useHealth } from '@/lib/engine/health'
import { useMarketData } from '@/lib/engine/marketData'
import { useRuns } from '@/lib/engine/runs'
import { useStrategies } from '@/lib/engine/strategies'
import type { PlanLine, RunCard, RunPlan, StrategyView } from '@/lib/engine/types'
import { fmtInt } from '@/lib/format'
import { runsDialog } from '@/lib/runsDialog'
import { toast } from '@/lib/toast'
import { cn } from '@/lib/utils'
import { workspace } from '@/workspace/controller'

/** This page's path; typed as a plain path like every page open (the router has one route for all pages). */
const PAGE_PATH: string = '/new-run'

/** The panel is worked out again after the typing pauses, and every 15 seconds for new prices. */
const PLAN_PAUSE_MS = 300
const PLAN_EVERY_MS = 15_000

/** Active strategies with an alert row for the instrument ("NSE:NIFTY"). */
export function strategiesFor(strategies: StrategyView[], instrument: string): StrategyView[] {
  const [exchange, name] = splitInstrument(instrument)
  return strategies.filter((s) => !s.retired_at && s.rows.some((r) => r.exchange === exchange && r.instrument === name))
}

/** The form's first values: the plan's defaults, the header's account, the first picked instrument and its strategy. */
export function startingValues(accountId: string, instruments: string[], strategies: StrategyView[]): RunValues {
  const instrument = instruments[0] ?? ''
  const strategy = strategiesFor(strategies, instrument)[0] ?? null
  return {
    label: '',
    accountId,
    lots: '',
    maxLoss: '',
    startSetting: PLAN_DEFAULTS.startSetting,
    alertAfter: strategy ? durationWords(strategy.alert_after_secs) : '',
    squareOffAfter: strategy ? durationWords(strategy.square_off_after_secs) : '',
    strategyId: strategy?.strategy_id ?? '',
    hedgeOn: PLAN_DEFAULTS.hedgeOn,
    hedgeDistance: PLAN_DEFAULTS.hedgeDistance,
    hedgeBuyAt: PLAN_DEFAULTS.hedgeBuyAt,
    hedgeSellAt: PLAN_DEFAULTS.hedgeSellAt,
    rollAt: PLAN_DEFAULTS.rollAt,
    instrument,
  }
}

/** A stopped run's settings for Start a copy: everything but the label, which is suggested again. */
export const copyValues = (card: RunCard): RunValues => ({ ...valuesOf(card), label: '' })

const TONE: Record<PlanLine['tone'], string> = { ok: '', note: 'text-muted-foreground', warn: 'text-warning', error: 'text-destructive' }

function PlanCards({ plan, error, onRetry, accountId }: { plan: RunPlan | undefined; error: unknown; onRetry: () => void; accountId: string }) {
  if (error && !plan)
    return (
      <Card>
        <CardContent>
          <ErrorState error={error} onRetry={onRetry} what="Could not work out what the run will do" />
        </CardContent>
      </Card>
    )
  if (!plan)
    return (
      <Card className="gap-3" aria-busy="true" aria-label="Loading">
        <CardHeader>
          <CardTitle>What this run will do</CardTitle>
        </CardHeader>
        <CardContent className="flex flex-col gap-2">
          {[90, 70, 80, 60].map((w) => (
            <Skeleton key={w} className="h-3" style={{ width: `${w}%` }} />
          ))}
        </CardContent>
      </Card>
    )
  return (
    <>
      <Card className="gap-3">
        <CardHeader>
          <CardTitle>What this run will do</CardTitle>
          <CardDescription>Worked out now from today’s list and prices</CardDescription>
        </CardHeader>
        <KeyValues rows={plan.will_do.map((l) => ({ name: l.label, value: <span className={TONE[l.tone]}>{l.words}</span> }))} />
      </Card>
      <Card className="gap-3">
        <CardHeader>
          <CardTitle>What it waits for</CardTitle>
          <CardDescription>{plan.waits_title}</CardDescription>
        </CardHeader>
        <CardContent className="flex flex-col gap-2">
          <CheckList
            rows={plan.waits.map((w) => ({
              key: w.key,
              done: w.done,
              words: w.words,
              blocks: w.key === 'paper_money' && !w.done,
              action:
                w.key === 'paper_money' && !w.done && accountId ? (
                  <Button size="sm" variant="outline" onClick={() => runsDialog.paperMoney(accountId)}>
                    <WalletIcon data-icon="inline-start" />
                    Set paper money
                  </Button>
                ) : undefined,
            }))}
          />
          <p className="text-muted-foreground">Without Market Data or the login it can still start; it then waits and says what for.</p>
        </CardContent>
      </Card>
    </>
  )
}

export type NewRunScreenProps = {
  values: RunValues
  set: (change: Partial<RunValues>) => void
  errors: RunErrors
  onLeave: (field: RunField) => void
  options: FieldOptions
  plan: RunPlan | undefined
  planError: unknown
  onRetryPlan: () => void
  /** the strategy the missing-signal times came from, while they are not edited */
  timesFrom: string | null
  labelSuggested: boolean
  /** the database is not reachable */
  dbDown: boolean
  onCancel: () => void
  onStart: () => void
}

/** The page without its data sources, so every state can be drawn from plain values (tests). */
export function NewRunScreen({ values, set, errors, onLeave, options, plan, planError, onRetryPlan, timesFrom, labelSuggested, dbDown, onCancel, onStart }: NewRunScreenProps) {
  const toFix = Object.values(errors).filter(Boolean).length
  const blocked = (plan?.cannot_start.length ?? 0) > 0
  return (
    <div className="mx-auto flex w-full max-w-[1280px] flex-col gap-4 p-4">
      <div className="flex flex-col gap-0.5">
        <h1 className="text-lg leading-snug font-semibold">New strategy run</h1>
        <p className="text-muted-foreground">A run follows one strategy’s alerts on one instrument for one client account. On paper, orders fill in the paper ledger.</p>
      </div>
      <div className={cn('grid items-start gap-4 lg:grid-cols-[minmax(0,1.5fr)_minmax(0,1fr)]', dbDown && 'opacity-60')}>
        <Card className="gap-4">
          <CardHeader>
            <CardTitle>Settings</CardTitle>
            <CardDescription>In the plan’s order, with its defaults</CardDescription>
            <CardAction>
              <ModeBadge mode="paper" size="sm" />
            </CardAction>
          </CardHeader>
          <CardContent>
            <RunFields
              values={values}
              set={set}
              errors={errors}
              onLeave={onLeave}
              options={options}
              labelHint={labelSuggested ? 'Suggested from the instrument and strategy' : undefined}
              timesFrom={timesFrom}
            />
          </CardContent>
          <CardFooter className="gap-2 border-t">
            <Button variant="outline" onClick={onCancel}>
              Cancel
            </Button>
            <span className="ml-auto min-w-0 text-right">
              {toFix > 0 ? (
                <span className="text-destructive">{toFix === 1 ? '1 field to fix' : `${toFix} fields to fix`}</span>
              ) : blocked ? (
                <span className="text-muted-foreground">{plan!.cannot_start.join(' ')}</span>
              ) : null}
            </span>
            <Button disabled={blocked || dbDown || !plan} onClick={onStart}>
              <PlayIcon data-icon="inline-start" />
              Start run…
            </Button>
          </CardFooter>
        </Card>
        <div className="flex min-w-0 flex-col gap-4">
          <PlanCards plan={plan} error={planError} onRetry={onRetryPlan} accountId={values.accountId} />
        </div>
      </div>
    </div>
  )
}

/** Start run… asks first with a summary (PICK 38). */
function StartDialog({ values, plan, strategyName, accountName, onStart, onBack }: { values: RunValues; plan: RunPlan; strategyName: string; accountName: string; onStart: () => Promise<void>; onBack: () => void }) {
  const [, name] = splitInstrument(values.instrument)
  const lots = Number(values.lots.trim().replaceAll(',', ''))
  const units = plan.lot_size ? ` (${fmtInt(lots * plan.lot_size)} units)` : ''
  const maxLoss = values.maxLoss.trim() ? `max loss ₹${fmtInt(Number(values.maxLoss.trim().replaceAll(',', '')))}` : 'no max loss'
  const hedge = values.hedgeOn ? `On, ${values.hedgeDistance.trim()}% from spot, bought ${values.hedgeBuyAt.trim()}, sold ${values.hedgeSellAt.trim()}` : 'Off'
  const atStart = plan.will_do.find((l) => l.key === 'at_start')
  const margin = plan.will_do.find((l) => l.key === 'margin')
  const label = values.label.trim() || plan.suggested_label || ''
  return (
    <AskDialog title={`Start ${label}?`} confirm="Start run" tone="primary" cancel="Back" icon={<PlayIcon data-icon="inline-start" />} wide onConfirm={onStart} onCancel={onBack}>
      <KeyValues
        className="px-0 text-foreground"
        rows={[
          {
            name: 'Run',
            value: (
              <>
                {label} <ModeBadge mode="paper" size="sm" />
              </>
            ),
          },
          { name: 'Follows', value: `${strategyName} on ${name} · ${accountName}` },
          { name: 'Quantity', value: `${fmtInt(lots)} ${lots === 1 ? 'lot' : 'lots'}${units} · ${maxLoss}` },
          { name: 'Hedge and roll', value: `${hedge} · roll ${values.rollAt.trim()}` },
          ...(atStart ? [{ name: 'At start', value: atStart.words }] : []),
          ...(margin ? [{ name: 'Margin', value: margin.words }] : []),
        ]}
      />
    </AskDialog>
  )
}

export function NewRunPage() {
  const navigate = useNavigate()
  const search = useLocation({ select: (l) => l.search as Record<string, unknown> })
  const health = useHealth()
  const [picked] = usePickedAccount()
  const accounts = useAccounts((s) => linkedAccounts(s.accounts)).data
  const strategies = useStrategies().data?.strategies
  const picks = useMarketData((s) => s.picks).data
  const runs = useRuns((p) => p.runs).data
  const instruments = (picks ?? []).map((p) => ({ exchange: p.exchange, name: p.name }))

  const [values, setValues] = useState<RunValues | null>(null)
  const [labelEdited, setLabelEdited] = useState(false)
  const [timesEdited, setTimesEdited] = useState(false)
  const [errors, setErrors] = useState<RunErrors>({})
  const [asking, setAsking] = useState(false)

  // Start a copy links here with the stopped run in the URL: fill the form from it once, then clear the URL
  const copyId = typeof search.copy === 'string' ? search.copy : null
  const [takenCopy, setTakenCopy] = useState<string | null>(null)
  const copyOf = copyId ? runs?.find((r) => r.run_id === copyId) : undefined
  if (copyId && copyOf && copyId !== takenCopy) {
    setTakenCopy(copyId)
    setValues(copyValues(copyOf))
    setLabelEdited(false)
    setTimesEdited(true)
    setErrors({})
  }
  // a run that is not there (any more) leaves the plain form
  const copyKnown = !copyId || !!runs
  useEffect(() => {
    if (copyId && runs) void navigate({ to: PAGE_PATH, search: {}, replace: true })
  }, [copyId, runs, navigate])

  // the first values once the accounts, strategies and picks have loaded
  const ready = !!accounts && !!strategies && !!picks
  if (!values && ready && copyKnown && !copyOf) setValues(startingValues(picked?.account_id ?? accounts[0]?.account_id ?? '', instruments.map((i) => instrumentKey(i.exchange, i.name)), strategies))

  const current = values ?? startingValues('', [], [])
  const strategy = strategies?.find((s) => s.strategy_id === current.strategyId) ?? null
  const form = toForm(current)
  const settled = useDebounced(JSON.stringify(form), PLAN_PAUSE_MS)
  const plan = useQuery({
    queryKey: ['engine', 'run-plan', settled],
    queryFn: () => engine.runPlan(JSON.parse(settled) as typeof form),
    enabled: !!values,
    staleTime: 0,
    refetchInterval: PLAN_EVERY_MS,
    placeholderData: (previous) => previous,
    retry: false,
  })
  const suggested = plan.data?.suggested_label ?? ''

  const set = (change: Partial<RunValues>) => {
    if ('label' in change) setLabelEdited(true)
    if ('alertAfter' in change || 'squareOffAfter' in change) setTimesEdited(true)
    setValues((v) => {
      let next = { ...(v ?? current), ...change }
      // a new instrument takes its first strategy; a new strategy brings its missing-signal times, until they are edited
      if ('instrument' in change && strategies) {
        const fits = strategiesFor(strategies, next.instrument)
        if (!fits.some((s) => s.strategy_id === next.strategyId)) next = { ...next, strategyId: fits[0]?.strategy_id ?? '' }
      }
      const chosen = strategies?.find((s) => s.strategy_id === next.strategyId)
      if (chosen && !timesEdited && !('alertAfter' in change) && !('squareOffAfter' in change))
        next = { ...next, alertAfter: durationWords(chosen.alert_after_secs), squareOffAfter: durationWords(chosen.square_off_after_secs) }
      return next
    })
  }
  const shown: RunValues = { ...current, label: labelEdited ? current.label : current.label || suggested }
  const candle = strategy?.candle_minutes ?? null
  const onLeave = (field: RunField) => setErrors((e) => ({ ...e, [field]: checkValues(shown, candle)[field] }))
  const onStart = () => {
    const all = checkValues(shown, candle)
    setErrors(all)
    if (Object.keys(all).length === 0) setAsking(true)
  }
  const start = async () => {
    try {
      const runId = await engine.startRun(toForm(shown))
      setAsking(false)
      toast.push({ tone: 'info', title: `${shown.label.trim()} started`, body: 'It follows the strategy’s next message, on paper.' })
      workspace.openLink(`/running?run=${runId}`)
    } catch (error) {
      if (error instanceof EngineError && error.problem.fields) {
        setErrors(errorsFromEngine(error.problem.fields))
        setAsking(false)
        failed('The run did not start', 'A setting needs fixing: see the fields marked in red.')
        return
      }
      throw error
    }
  }
  const accountName = accounts?.find((a) => a.account_id === shown.accountId)?.name ?? ''
  return (
    <>
      <NewRunScreen
        values={shown}
        set={set}
        errors={errors}
        onLeave={onLeave}
        options={{ accounts: accounts ?? [], strategies: strategies ?? [], instruments, lotSize: plan.data?.lot_size ?? null }}
        plan={values ? plan.data : undefined}
        planError={plan.error}
        onRetryPlan={() => void plan.refetch()}
        timesFrom={!timesEdited && strategy ? strategy.name : null}
        labelSuggested={!labelEdited && !!suggested}
        dbDown={health?.database.state === 'down'}
        onCancel={() => workspace.open('/running')}
        onStart={onStart}
      />
      {asking && plan.data && <StartDialog values={shown} plan={plan.data} strategyName={strategy?.name ?? ''} accountName={accountName} onStart={start} onBack={() => setAsking(false)} />}
    </>
  )
}
