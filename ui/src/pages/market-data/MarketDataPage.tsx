// Market Data (brief ALG-5 parts 5b and 5c, approved previews docs/design/screens/market-data): set up the provider,
// see the connection, the stream, today's instrument list, the spot prices, the option prices in each picked
// instrument's 4% window and the connection log; run Check now, reconnect, change the keys or disconnect.
import { useRef, useState } from 'react'
import { useQueryClient } from '@tanstack/react-query'
import { EllipsisVerticalIcon, KeyRoundIcon, ListChecksIcon, PlugZapIcon, RefreshCwIcon, UnplugIcon } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'
import { Dialog, DialogClose, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog'
import { DropdownMenu, DropdownMenuContent, DropdownMenuGroup, DropdownMenuItem, DropdownMenuSeparator, DropdownMenuTrigger } from '@/components/ui/dropdown-menu'
import { Skeleton } from '@/components/ui/skeleton'
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip'
import { PageHeader } from '@/components/app/data'
import { ErrorState } from '@/components/app/states'
import { brand } from '@/lib/brand'
import { EngineError, engine } from '@/lib/engine/api'
import { acceptStatus, useMarketData, useMarketDataLog, usePrices } from '@/lib/engine/marketData'
import type { CheckReport, LogRow, MarketDataStatus, PricesView } from '@/lib/engine/types'
import { toast } from '@/lib/toast'
import { Banners } from './banners'
import { ConnectionCard, ListCard, LogCard, StreamCard } from './cards'
import { CheckDialog, type CheckRun } from './CheckDialog'
import { SpotCard, WindowCard } from './prices'
import { SetUpForm, type SetUpValues } from './SetUpForm'

const DESCRIPTION = 'Spot and option prices and the daily instrument list, from your Market Data provider.'

export type MarketDataActions = {
  setUp: (values: SetUpValues) => Promise<void>
  connect: () => void
  reconnect: () => void
  retryNow: () => void
  disconnect: () => Promise<void>
  /** Check now (rule H3): every check, run at once. */
  check: () => Promise<CheckReport>
  busy: boolean
}

function NextSteps() {
  return (
    <Card className="gap-3">
      <CardHeader>
        <CardTitle className="text-sm">What happens next</CardTitle>
      </CardHeader>
      <CardContent>
        <ol className="flex list-decimal flex-col gap-1.5 pl-4">
          <li>{brand.product} logs in and starts the price stream.</li>
          <li>It downloads today’s instrument list: lot sizes, freeze quantities, strikes and expiry dates.</li>
          <li>You pick the instruments to trade on the Instruments page; their prices start streaming.</li>
          <li>From then on it logs in at 08:25 and downloads the list at 08:30 IST on each trading day by itself.</li>
        </ol>
      </CardContent>
    </Card>
  )
}

function SetUpCards({ md, actions }: { md: MarketDataStatus; actions: MarketDataActions }) {
  return (
    <div className="grid items-start gap-4 lg:grid-cols-2">
      <Card className="gap-3">
        <CardHeader>
          <CardTitle className="text-sm">Set up Market Data</CardTitle>
          <CardDescription>Enter the Market Data API details your broker gave you.</CardDescription>
        </CardHeader>
        <SetUpForm keyStore={md.key_store} server={md.server ?? ''} onSubmit={actions.setUp} />
      </Card>
      <NextSteps />
    </div>
  )
}

function DisconnectDialog({ open, onOpenChange, picks, onDisconnect }: { open: boolean; onOpenChange: (open: boolean) => void; picks: number; onDisconnect: () => Promise<void> }) {
  const [busy, setBusy] = useState(false)
  const streams = picks === 0 ? 'nothing new can be picked' : picks === 1 ? 'the picked instrument stops streaming' : `the ${picks} picked instruments stop streaming`
  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent showCloseButton={false}>
        <DialogHeader>
          <DialogTitle>Disconnect Market Data?</DialogTitle>
          <DialogDescription>
            Strategy runs open nothing new without prices, and {streams}. {brand.product} logs out of the server now and logs in again at 08:25 IST on the next
            trading day, or when you press Connect.
          </DialogDescription>
        </DialogHeader>
        <DialogFooter>
          <DialogClose render={<Button variant="outline" disabled={busy} />}>Cancel</DialogClose>
          <Button
            variant="destructive"
            disabled={busy}
            onClick={() => {
              setBusy(true)
              void onDisconnect().finally(() => {
                setBusy(false)
                onOpenChange(false)
              })
            }}
          >
            <UnplugIcon data-icon="inline-start" />
            Disconnect
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  )
}

function ChangeKeysDialog({ open, onOpenChange, md, onSetUp }: { open: boolean; onOpenChange: (open: boolean) => void; md: MarketDataStatus; onSetUp: (values: SetUpValues) => Promise<void> }) {
  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent className="sm:max-w-lg">
        <DialogHeader>
          <DialogTitle>Change the Market Data keys</DialogTitle>
          <DialogDescription>Logs in with the new details first; the ones in use now stay if the login fails.</DialogDescription>
        </DialogHeader>
        <div className="-mx-4">
          <SetUpForm
            keyStore={md.key_store}
            server={md.server ?? ''}
            onCancel={() => onOpenChange(false)}
            onSubmit={async (values) => {
              await onSetUp(values)
              onOpenChange(false)
            }}
          />
        </div>
      </DialogContent>
    </Dialog>
  )
}

function HeaderActions({
  md,
  actions,
  onCheck,
  onChangeKeys,
  onDisconnect,
}: {
  md: MarketDataStatus
  actions: MarketDataActions
  onCheck: () => void
  onChangeKeys: () => void
  onDisconnect: () => void
}) {
  const loggedIn = md.session !== null
  return (
    <>
      <Button variant="outline" onClick={onCheck}>
        <ListChecksIcon data-icon="inline-start" />
        Check now
      </Button>
      {loggedIn ? (
        <Button variant="outline" disabled={actions.busy} onClick={actions.reconnect}>
          <RefreshCwIcon data-icon="inline-start" />
          Reconnect
        </Button>
      ) : (
        <Button disabled={actions.busy || md.connection.state === 'logging_in'} onClick={actions.connect}>
          <PlugZapIcon data-icon="inline-start" />
          Connect
        </Button>
      )}
      <DropdownMenu>
        <Tooltip>
          <TooltipTrigger render={<DropdownMenuTrigger render={<Button variant="ghost" size="icon" aria-label="More: change keys, disconnect" />} />}>
            <EllipsisVerticalIcon />
          </TooltipTrigger>
          <TooltipContent>More: change keys, disconnect</TooltipContent>
        </Tooltip>
        <DropdownMenuContent align="end" className="w-48">
          <DropdownMenuGroup>
            <DropdownMenuItem onClick={onChangeKeys}>
              <KeyRoundIcon />
              Change keys
            </DropdownMenuItem>
          </DropdownMenuGroup>
          {loggedIn && (
            <>
              <DropdownMenuSeparator />
              <DropdownMenuGroup>
                <DropdownMenuItem variant="destructive" onClick={onDisconnect}>
                  <UnplugIcon />
                  Disconnect
                </DropdownMenuItem>
              </DropdownMenuGroup>
            </>
          )}
        </DropdownMenuContent>
      </DropdownMenu>
    </>
  )
}

export type MarketDataViewProps = {
  md?: MarketDataStatus
  log?: LogRow[]
  prices?: PricesView
  error: unknown
  logError: unknown
  pricesError: unknown
  onRetry: () => void
  onRetryLog: () => void
  onRetryPrices: () => void
  actions: MarketDataActions
}

/** Check now: one run at a time; a run's answer is shown only while the dialog it was started from is open. */
function useCheckNow(check: () => Promise<CheckReport>) {
  const [run, setRun] = useState<CheckRun | null>(null)
  const latest = useRef(0)
  const start = () => {
    const id = ++latest.current
    setRun({ state: 'checking' })
    check().then(
      (report) => id === latest.current && setRun({ state: 'done', report }),
      (error: unknown) => id === latest.current && setRun({ state: 'failed', error }),
    )
  }
  const close = () => {
    latest.current += 1
    setRun(null)
  }
  return { run, start, close }
}

/** The page without its data sources, so every state can be drawn from plain values (tests). */
export function MarketDataView({ md, log, prices, error, logError, pricesError, onRetry, onRetryLog, onRetryPrices, actions }: MarketDataViewProps) {
  const [dialog, setDialog] = useState<'disconnect' | 'keys' | null>(null)
  const checkNow = useCheckNow(actions.check)
  const setUp = md && md.connection.state !== 'not_set_up' && md.connection.state !== 'no_key_store'
  return (
    <div className="mx-auto flex w-full max-w-[1280px] flex-col gap-4 p-4">
      <PageHeader
        title="Market Data"
        description={DESCRIPTION}
        actions={
          setUp && md ? (
            <HeaderActions md={md} actions={actions} onCheck={checkNow.start} onChangeKeys={() => setDialog('keys')} onDisconnect={() => setDialog('disconnect')} />
          ) : undefined
        }
      />
      {!md && !error && (
        <div className="grid gap-4 lg:grid-cols-3" aria-busy="true" aria-label="Loading">
          {[0, 1, 2].map((i) => (
            <Skeleton key={i} className="h-44" />
          ))}
        </div>
      )}
      {!md && <ErrorState error={error} what="Could not read Market Data" onRetry={onRetry} className="w-auto" />}
      {md && !setUp && <SetUpCards md={md} actions={actions} />}
      {md && setUp && (
        <>
          <Banners md={md} actions={{ onReconnect: actions.reconnect, onRetryNow: actions.retryNow, onChangeKeys: () => setDialog('keys'), busy: actions.busy }} />
          <div className="grid items-start gap-4 lg:grid-cols-3">
            <ConnectionCard md={md} />
            <StreamCard md={md} prices={prices} />
            <ListCard md={md} />
          </div>
          <SpotCard prices={prices} error={pricesError} onRetry={onRetryPrices} />
          <WindowCard prices={prices} md={md} error={pricesError} onRetry={onRetryPrices} />
          <LogCard rows={log} error={logError} onRetry={onRetryLog} />
          <CheckDialog run={checkNow.run} onClose={checkNow.close} onRunAgain={checkNow.start} />
          <DisconnectDialog open={dialog === 'disconnect'} onOpenChange={(o) => setDialog(o ? 'disconnect' : null)} picks={md.picks.length} onDisconnect={actions.disconnect} />
          <ChangeKeysDialog open={dialog === 'keys'} onOpenChange={(o) => setDialog(o ? 'keys' : null)} md={md} onSetUp={actions.setUp} />
        </>
      )}
    </div>
  )
}

/** A failed action: what failed, the engine's words and the trace id (standard 9.10). */
function failed(what: string, error: unknown) {
  const body = error instanceof EngineError ? `${error.problem.detail} (trace id ${error.problem.trace_id})` : error instanceof Error ? error.message : String(error)
  toast.push({ tone: 'bad', title: what, body })
}

export function MarketDataPage() {
  const qc = useQueryClient()
  const status = useMarketData()
  const log = useMarketDataLog()
  const prices = usePrices()
  const [busy, setBusy] = useState(false)
  const run = (what: string, call: () => Promise<MarketDataStatus>) => async () => {
    setBusy(true)
    try {
      acceptStatus(qc, await call())
    } catch (error) {
      failed(what, error)
    } finally {
      setBusy(false)
    }
  }
  const actions: MarketDataActions = {
    // a refusal is shown by the form itself, next to the fields
    setUp: async (v) => acceptStatus(qc, await engine.setUpMarketData(v.provider, v.server, v.key, v.secret)),
    connect: () => void run('Could not connect', engine.connectMarketData)(),
    reconnect: () => void run('Could not reconnect', engine.reconnectMarketData)(),
    retryNow: () => void run('Could not try again', engine.retryMarketDataNow)(),
    disconnect: run('Could not disconnect', engine.disconnectMarketData),
    check: engine.checkMarketData,
    busy,
  }
  return (
    <MarketDataView
      md={status.data}
      log={log.data}
      prices={prices.data}
      error={status.error}
      logError={log.error}
      pricesError={prices.error}
      onRetry={() => void status.refetch()}
      onRetryLog={() => void log.refetch()}
      onRetryPrices={() => void prices.refetch()}
      actions={actions}
    />
  )
}
