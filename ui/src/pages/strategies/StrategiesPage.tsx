// Strategies (brief ALG-7 part 7a, approved preview docs/design/screens/strategies): each strategy runs as a script in
// TradingView and sends its side at every finished candle; the app keeps a short record of each one (name, candle
// length, sides, missing-signal times, secret code in the key store), maps its alerts to instruments and checks every
// message. The list on the left; the picked strategy on the right with its alert rows, the TradingView steps, its
// settings, script copies and history. An in-app alert's button opens a dialog here through the URL
// ("/strategies?strategy=…&add_alert=NIFTY", "&add_script=1"). Nothing here trades (rule G1).
import { useEffect, useState } from 'react'
import { useQuery, useQueryClient } from '@tanstack/react-query'
import { useLocation, useNavigate } from '@tanstack/react-router'
import { ArchiveIcon, CirclePlusIcon, KeyRoundIcon, RotateCwIcon, Trash2Icon, WorkflowIcon } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { Card, CardHeader, CardTitle } from '@/components/ui/card'
import { Empty, EmptyContent, EmptyDescription, EmptyHeader, EmptyMedia, EmptyTitle } from '@/components/ui/empty'
import { Skeleton } from '@/components/ui/skeleton'
import { PageHeader } from '@/components/app/data'
import { ErrorState } from '@/components/app/states'
import type { LampContext } from '@/components/app/strategyWords'
import { useToday } from '@/hooks/use-today'
import { failed } from '@/lib/accountDialog'
import { brand } from '@/lib/brand'
import { copyText } from '@/lib/clipboard'
import { useAlertAddressStatus } from '@/lib/engine/alertAddress'
import { engine } from '@/lib/engine/api'
import { useHealth } from '@/lib/engine/health'
import { useRuns } from '@/lib/engine/runs'
import { reloadStrategies, useStrategies } from '@/lib/engine/strategies'
import type { AlertRowView, RunCard, StrategiesView, StrategyView } from '@/lib/engine/types'
import { fmtClock } from '@/lib/format'
import { toast } from '@/lib/toast'
import { workspace } from '@/workspace/controller'
import { HistoryCard, ScriptsCard, SettingsCard, TradingViewCard, type StepAddress } from './cards'
import { AlertsCard, DetailHead, StateBanner, isChangeable, type StrategyActions } from './detail'
import { AddAlertDialog, AddScriptDialog, ConfirmDialog, ViewScriptDialog, useScriptCopy } from './dialogs'
import { StrategyList, StrategyListSkeleton } from './list'
import { StrategyFormDialog, alertsWords } from './StrategyFormDialog'

/** This page's path; typed as a plain path like every page open (the router has one route for all pages). */
const PAGE_PATH: string = '/strategies'

/** The picked strategy: the URL's or the operator's pick while it exists, else the first in the list. */
export function pickedStrategy(view: StrategiesView | undefined, selected: string | null): StrategyView | null {
  if (!view) return null
  return view.strategies.find((s) => s.strategy_id === selected) ?? view.strategies[0] ?? null
}

/** The picked strategy and its cards. */
function Detail({
  view,
  strategy,
  ctx,
  address,
  today,
  runs,
  actions,
}: {
  view: StrategiesView
  strategy: StrategyView
  ctx: LampContext
  address: StepAddress | null
  today: string
  runs?: RunCard[]
  actions: StrategyActions
}) {
  const [stepsRowId, setStepsRowId] = useState<string | null>(null)
  const stepsRow = strategy.rows.find((r) => r.alert_row_id === stepsRowId) ?? strategy.rows[0] ?? null
  const showSteps = (row: AlertRowView) => {
    setStepsRowId(row.alert_row_id)
    document.getElementById('tradingview-steps')?.scrollIntoView({ behavior: 'smooth', block: 'start' })
  }
  const plain = !!strategy.retired_at || strategy.development
  const settings = <SettingsCard strategy={strategy} keyStore={view.key_store} stale={ctx.stale} actions={actions} />
  const scripts = <ScriptsCard strategy={strategy} stale={ctx.stale} actions={actions} />
  const history = <HistoryCard strategy={strategy} />
  return (
    <div className="flex min-w-0 flex-col gap-4">
      <DetailHead strategy={strategy} stale={ctx.stale} actions={actions} />
      <StateBanner strategy={strategy} />
      <AlertsCard strategy={strategy} ctx={ctx} today={today} runs={runs} actions={actions} onSteps={showSteps} />
      <div className="grid items-start gap-4 lg:grid-cols-2">
        <div className="flex min-w-0 flex-col gap-4">
          {plain ? (
            settings
          ) : (
            <div id="tradingview-steps" className="scroll-mt-4">
              <TradingViewCard strategy={strategy} row={stepsRow} view={view} address={address} today={today} actions={actions} />
            </div>
          )}
        </div>
        <div className="flex min-w-0 flex-col gap-4">
          {plain ? (
            <>
              {history}
              {scripts}
            </>
          ) : (
            <>
              {settings}
              {scripts}
              {history}
            </>
          )}
        </div>
      </div>
    </div>
  )
}

function DetailSkeleton() {
  return (
    <div className="flex min-w-0 flex-col gap-4" aria-busy="true" aria-label="Loading">
      <div className="flex w-80 flex-col gap-2">
        <Skeleton className="h-5 w-1/2" />
        <Skeleton className="h-3 w-4/5" />
      </div>
      <Skeleton className="h-40" />
      <div className="grid gap-4 lg:grid-cols-2">
        <Skeleton className="h-56" />
        <Skeleton className="h-56" />
      </div>
    </div>
  )
}

function NoStrategies({ onAdd }: { onAdd: () => void }) {
  return (
    <Card className="gap-3">
      <CardHeader>
        <CardTitle>Strategies</CardTitle>
      </CardHeader>
      <Empty className="py-8">
        <EmptyHeader>
          <EmptyMedia variant="icon">
            <WorkflowIcon />
          </EmptyMedia>
          <EmptyTitle>No strategies yet</EmptyTitle>
          <EmptyDescription>
            Each strategy runs as a script in TradingView. Add it here with its candle length and the sides it sends; {brand.product} makes its secret code. Then make one TradingView
            alert per instrument.
          </EmptyDescription>
        </EmptyHeader>
        <EmptyContent>
          <Button onClick={onAdd}>
            <CirclePlusIcon data-icon="inline-start" />
            Add strategy
          </Button>
        </EmptyContent>
      </Empty>
    </Card>
  )
}

export type StrategiesScreenProps = {
  view?: StrategiesView
  /** the alert address for step 3 of In TradingView; null until one is saved */
  address?: StepAddress | null
  error: unknown
  /** the view on screen is not current: why ("the database is not reachable"), or null while it is */
  staleReason: string | null
  /** the IST day, "2026-12-15" */
  today: string
  /** the strategy runs, for the runs each alert row reaches; undefined until they have loaded */
  runs?: RunCard[]
  selected: string | null
  onSelect: (strategyId: string) => void
  onAdd: () => void
  onRetry: () => void
  actions: StrategyActions
}

/** The page without its data sources, so every state can be drawn from plain values (tests). */
export function StrategiesScreen({ view, address = null, error, staleReason, today, runs, selected, onSelect, onAdd, onRetry, actions }: StrategiesScreenProps) {
  const strategy = pickedStrategy(view, selected)
  const stale = !!view && staleReason !== null
  const ctx: LampContext = { stale, asOf: view?.as_of ?? '', marketOpen: view?.market_open ?? false, nextOpen: view?.next_open ?? '' }
  const any = !!view && view.strategies.length > 0
  return (
    <div className="mx-auto flex w-full max-w-[1280px] flex-col gap-4 p-4">
      <PageHeader
        title="Strategies"
        description={`Each strategy runs as a script in TradingView and sends its side at every finished candle. ${brand.product} keeps a short record of each one, maps its alerts to instruments and checks every message.`}
        actions={
          any ? (
            <Button disabled={stale} onClick={onAdd}>
              <CirclePlusIcon data-icon="inline-start" />
              Add strategy
            </Button>
          ) : undefined
        }
      />
      {stale && (
        <p className="flex flex-wrap items-center gap-2 text-warning" role="status">
          Not updating since {fmtClock(view.as_of)}: {staleReason}
          <Button size="sm" variant="outline" onClick={onRetry}>
            <RotateCwIcon data-icon="inline-start" />
            Try again
          </Button>
        </p>
      )}
      {!view && !error && (
        <div className="grid items-start gap-4 lg:grid-cols-[256px_minmax(0,1fr)]">
          <StrategyListSkeleton />
          <DetailSkeleton />
        </div>
      )}
      {!view && <ErrorState error={error} what="Could not read the strategies" onRetry={onRetry} className="w-auto" />}
      {view && !any && <NoStrategies onAdd={onAdd} />}
      {view && strategy && (
        <div className="grid items-start gap-4 lg:grid-cols-[256px_minmax(0,1fr)]">
          <StrategyList strategies={view.strategies} selected={strategy.strategy_id} ctx={ctx} onSelect={onSelect} />
          <div className={stale ? 'opacity-60' : undefined}>
            <Detail key={strategy.strategy_id} view={view} strategy={strategy} ctx={ctx} address={address} today={today} runs={runs} actions={actions} />
          </div>
        </div>
      )}
    </div>
  )
}

/** The dialog open on the page, by the ids it acts on (the strategy itself is read from the newest view). */
type DialogState =
  | { kind: 'add' }
  | { kind: 'edit'; id: string }
  | { kind: 'new_code'; id: string }
  | { kind: 'retire'; id: string }
  | { kind: 'add_alert'; id: string; search: string }
  | { kind: 'remove'; id: string; rowId: string }
  | { kind: 'add_script'; id: string }
  | { kind: 'view_script'; id: string; scriptId: string }

function ViewScript({ strategy, scriptId, onClose }: { strategy: StrategyView; scriptId: string; onClose: () => void }) {
  const q = useScriptCopy(scriptId)
  return (
    <ViewScriptDialog
      strategyName={strategy.name}
      script={q.data}
      error={q.error}
      onRetry={() => void q.refetch()}
      onCopy={(text) => (copyText(text) ? toast.push({ tone: 'info', title: 'Script copied', body: 'The script copy’s text is on the clipboard.' }) : failed('Could not copy the script', 'The clipboard did not take it.'))}
      onClose={onClose}
    />
  )
}

function AddAlert({ strategy, search, onAdd, onCancel }: { strategy: StrategyView; search: string; onAdd: Parameters<typeof AddAlertDialog>[0]['onAdd']; onCancel: () => void }) {
  const q = useQuery({ queryKey: ['engine', 'strategy-instruments'], queryFn: () => engine.strategyInstruments(), staleTime: 0, retry: false })
  return <AddAlertDialog strategy={strategy} initialSearch={search} options={q.data} optionsError={q.error} onRetryOptions={() => void q.refetch()} onAdd={onAdd} onCancel={onCancel} />
}

export function StrategiesPage() {
  const qc = useQueryClient()
  const q = useStrategies()
  const address = useAlertAddressStatus((s): StepAddress | null => (s.address ? { url: s.address, working: s.state.state === 'working' } : null)).data ?? null
  const health = useHealth()
  const today = useToday()
  const runs = useRuns((p) => p.runs).data
  const navigate = useNavigate()
  const search = useLocation({ select: (l) => l.search as Record<string, unknown> })
  const [selected, setSelected] = useState<string | null>(null)
  const [dialog, setDialog] = useState<DialogState | null>(null)
  const view = q.data

  // an in-app alert's button links here with its strategy and dialog in the URL: take them once, while rendering
  // (React's "adjusting state when a prop changes"), then clear the URL so Back does not open the dialog again
  const linkStrategy = typeof search.strategy === 'string' ? search.strategy : null
  const linkKey = linkStrategy ? JSON.stringify(search) : null
  const [takenLink, setTakenLink] = useState<string | null>(null)
  if (linkKey !== takenLink) {
    setTakenLink(linkKey)
    if (linkStrategy) {
      setSelected(linkStrategy)
      if (search.add_alert !== undefined) setDialog({ kind: 'add_alert', id: linkStrategy, search: String(search.add_alert) })
      else if (search.add_script !== undefined) setDialog({ kind: 'add_script', id: linkStrategy })
    }
  }
  useEffect(() => {
    if (linkKey) void navigate({ to: PAGE_PATH, search: {}, replace: true })
  }, [linkKey, navigate])

  const close = () => setDialog(null)
  const done = (title: string, body: string) => {
    setDialog(null)
    reloadStrategies(qc)
    toast.push({ tone: 'info', title, body })
  }
  const actions: StrategyActions = {
    edit: (s) => setDialog({ kind: 'edit', id: s.strategy_id }),
    newCode: (s) => setDialog({ kind: 'new_code', id: s.strategy_id }),
    retire: (s) => setDialog({ kind: 'retire', id: s.strategy_id }),
    reuse: async (s) => {
      try {
        await engine.useStrategyAgain(s.strategy_id)
        done(`${s.name} is in use again`, 'Its messages are accepted again, with the same secret code. Turn its TradingView alerts back on.')
      } catch (error) {
        failed(`Could not use ${s.name} again`, error)
      }
    },
    addAlert: (s, text) => setDialog({ kind: 'add_alert', id: s.strategy_id, search: text ?? '' }),
    removeAlert: (s, row) => setDialog({ kind: 'remove', id: s.strategy_id, rowId: row.alert_row_id }),
    addScript: (s) => setDialog({ kind: 'add_script', id: s.strategy_id }),
    viewScript: (s, scriptId) => setDialog({ kind: 'view_script', id: s.strategy_id, scriptId }),
    copySecret: (s) => {
      engine
        .copySecretCode(s.strategy_id)
        .then(() => toast.push({ tone: 'info', title: 'Secret code copied', body: `Paste it into the ${s.name} script’s Secret code setting in TradingView.` }))
        .catch((error: unknown) => failed(`Could not copy ${s.name}’s secret code`, error))
    },
    copy: (text, what) => (copyText(text) ? toast.push({ tone: 'info', title: `${what} copied`, body: text }) : failed(`Could not copy the ${what.toLowerCase()}`, 'The clipboard did not take it.')),
    openRun: (runId) => workspace.openLink(`/running?run=${runId}`),
  }

  const dbDown = health?.database.state === 'down'
  const staleReason = !view ? null : dbDown ? 'the database is not reachable.' : q.isRefetchError ? `${q.error instanceof Error ? q.error.message : 'the last read failed.'}` : null
  const target = dialog && 'id' in dialog ? view?.strategies.find((s) => s.strategy_id === dialog.id) : undefined
  const canChange = !!target && isChangeable(target)

  return (
    <>
      <StrategiesScreen
        view={view}
        address={address}
        error={q.error}
        staleReason={staleReason}
        today={today}
        runs={runs}
        selected={selected}
        onSelect={setSelected}
        onAdd={() => setDialog({ kind: 'add' })}
        onRetry={() => void q.refetch()}
        actions={actions}
      />
      {view && dialog?.kind === 'add' && (
        <StrategyFormDialog
          strategy={null}
          presets={view.presets}
          keyStore={view.key_store}
          onAdd={async (form) => {
            const id = await engine.addStrategy(form)
            setSelected(id)
            done(`${form.name} added`, 'Its secret code is in this computer’s key store. Next, add an alert for each instrument whose chart runs the script.')
          }}
          onEdit={async () => undefined}
          onCancel={close}
        />
      )}
      {view && target && canChange && dialog?.kind === 'edit' && (
        <StrategyFormDialog
          strategy={target}
          presets={view.presets}
          keyStore={view.key_store}
          onAdd={async () => undefined}
          onEdit={async (s, settings) => {
            await engine.editStrategy(s.strategy_id, settings)
            done(`${s.name} saved`, 'A message is checked with the settings in force when it arrives.')
          }}
          onCancel={close}
        />
      )}
      {target && canChange && dialog?.kind === 'new_code' && (
        <ConfirmDialog
          title={target.secret.state === 'kept' ? `Make a new secret code for ${target.name}?` : `Make a secret code for ${target.name}?`}
          note="The new code goes to this computer’s key store. Copy it from the strategy afterwards."
          confirm="Make new code"
          icon={<KeyRoundIcon data-icon="inline-start" />}
          onConfirm={async () => {
            await engine.newSecretCode(target.strategy_id)
            done(`New secret code for ${target.name}`, `Copy it into the script’s Secret code setting, then make ${target.name}’s TradingView alerts again.`)
          }}
          onCancel={close}
        >
          {target.secret.state === 'kept' ? 'The current code stops working at once: every message that still carries it is rejected. ' : `The key store has no code for ${target.name}, so its messages are rejected. `}
          TradingView keeps the code inside each alert, so make {target.name}’s alerts again with the new code{alertsWords(target) ? ` (${alertsWords(target)})` : ''}.
        </ConfirmDialog>
      )}
      {target && canChange && dialog?.kind === 'retire' && (
        <ConfirmDialog
          title={`Retire ${target.name}?`}
          note={`${target.name} stays in the list, greyed, with its alerts, script copies and records. Use again brings it back with the same name and secret code.`}
          confirm="Retire"
          icon={<ArchiveIcon data-icon="inline-start" />}
          onConfirm={async () => {
            await engine.retireStrategy(target.strategy_id)
            done(`${target.name} retired`, 'Its messages are rejected from now on. Its records stay.')
          }}
          onCancel={close}
        >
          From then on its messages are rejected, like an unknown strategy’s.{' '}
          {target.rows.length > 0 ? `Delete or stop its TradingView alerts (${target.rows.map((r) => r.instrument).join(', ')}) too.` : ''}
        </ConfirmDialog>
      )}
      {target && canChange && dialog?.kind === 'add_alert' && (
        <AddAlert
          strategy={target}
          search={dialog.search}
          onAdd={async (option) => {
            await engine.addAlertRow(target.strategy_id, option.exchange, option.name)
            done(`Alert added for ${option.name}`, `Make the TradingView alert on ${option.name}’s ${target.candle_minutes}-minute chart: the steps are on the strategy.`)
          }}
          onCancel={close}
        />
      )}
      {target &&
        canChange &&
        dialog?.kind === 'remove' &&
        (() => {
          const row = target.rows.find((r) => r.alert_row_id === dialog.rowId)
          if (!row) return null
          return (
            <ConfirmDialog
              title={`Remove the ${row.instrument} alert from ${target.name}?`}
              note={`The alerts already received stay in the records. Adding ${row.instrument} again later makes a new row.`}
              confirm="Remove"
              icon={<Trash2Icon data-icon="inline-start" />}
              onConfirm={async () => {
                await engine.removeAlertRow(target.strategy_id, row.alert_row_id)
                done(`${row.instrument} alert removed`, `${target.name}’s messages for ${row.instrument} are rejected from now on. Delete that alert in TradingView too.`)
              }}
              onCancel={close}
            >
              {target.name}’s messages for {row.instrument} are rejected from then on (not mapped). Delete that alert in TradingView too.
            </ConfirmDialog>
          )
        })()}
      {view && target && canChange && dialog?.kind === 'add_script' && (
        <AddScriptDialog
          strategy={target}
          presets={view.presets}
          today={today}
          onSave={async (form) => {
            await engine.addScriptCopy(target.strategy_id, form)
            done(`Script copy ${form.version} saved`, `It is ${target.name}’s copy in use; messages should carry script_version ${form.version}.`)
          }}
          onCancel={close}
        />
      )}
      {target && dialog?.kind === 'view_script' && <ViewScript strategy={target} scriptId={dialog.scriptId} onClose={close} />}
    </>
  )
}
