// Interactive API (brief ALG-6 part 6b, approved preview docs/design/screens/interactive-api): the broker session,
// margin, order book and positions of the client account picked in the header, read-only, with the session log.
// "Check margin" reads the margin now; "Log in" and "Log in again" log in the account's way (with the key and secret,
// or on the broker's page with the password and TOTP; brief ALG-13); "Log out" asks first. While the page is open the engine reads the margin every 15 s and the
// order book and positions every 10 s (rules C2 and C3); nothing here can place, change or cancel an order (rule E1).
// Brief ALG-9: the Position match card shows the account's last match of its live runs with these positions (E6), and
// the order book and positions name the live run behind each row (E4).
import { useState } from 'react'
import { useQueryClient } from '@tanstack/react-query'
import { EllipsisVerticalIcon, LogInIcon, LogOutIcon, WalletIcon } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { DropdownMenu, DropdownMenuContent, DropdownMenuGroup, DropdownMenuItem, DropdownMenuTrigger } from '@/components/ui/dropdown-menu'
import { Skeleton } from '@/components/ui/skeleton'
import { Spinner } from '@/components/ui/spinner'
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip'
import { canLogOut } from '@/components/app/accountWords'
import { interactiveBanner } from '@/components/app/brokerWords'
import { PageHeader } from '@/components/app/data'
import { positionMatchWords } from '@/components/app/matchWords'
import { ErrorState } from '@/components/app/states'
import { useToday } from '@/hooks/use-today'
import { accountDialog, failed, logIn } from '@/lib/accountDialog'
import { useAccounts, usePickedAccount } from '@/lib/engine/accounts'
import { engine } from '@/lib/engine/api'
import { brokerViewKey, useAccountLog, useBrokerView } from '@/lib/engine/broker'
import { useRuns } from '@/lib/engine/runs'
import type { AccountView, AccountsStatus, BrokerView, RunsPublished, SessionLogRow } from '@/lib/engine/types'
import { workspace } from '@/workspace/controller'
import { routeOf } from '@/workspace/pages'
import { MarginCard, MatchCard, NoAccountCard, OrdersCard, PageBanner, PositionsCard, SessionCard, SessionLogCard } from './cards'

export type InteractiveActions = {
  checkMargin: (a: AccountView) => void
  tryNow: (a: AccountView) => void
  logIn: (a: AccountView) => void
  logOut: (a: AccountView) => void
  /** "Open Client accounts" before any account exists */
  openAccounts?: () => void
  /** "Running strategies" on a live run that differs from the broker */
  openRun: (runId: string) => void
  retryView: () => void
  retryLog: () => void
}

export type InteractiveViewProps = {
  status?: AccountsStatus
  statusError: unknown
  /** the account the header picks; null without a linked account */
  account: AccountView | null
  view?: BrokerView
  viewError: unknown
  log?: SessionLogRow[]
  logError: unknown
  /** the runs as last published: their live runs on the account and its last match with the broker (ALG-9 E4, E6) */
  runs?: Pick<RunsPublished, 'runs' | 'broker_matches' | 'market_open'>
  /** the IST day, "2026-12-15" */
  today: string
  /** a "Check margin" or "Try now" read is under way */
  checking: boolean
  tryingNow: boolean
  actions: InteractiveActions
  onRetryStatus: () => void
}

function Actions({ account, loginUnderWay, checking, actions }: { account: AccountView; loginUnderWay: boolean; checking: boolean; actions: InteractiveActions }) {
  const loggedIn = account.state.state === 'logged_in'
  const canLogIn = account.state.state !== 'keys_unavailable' && account.state.state !== 'no_login_needed'
  return (
    <>
      {loggedIn && (
        <Button variant="outline" disabled={checking} onClick={() => actions.checkMargin(account)}>
          {checking ? <Spinner data-icon="inline-start" /> : <WalletIcon data-icon="inline-start" />}
          Check margin
        </Button>
      )}
      {canLogIn && (
        <Button variant={loggedIn ? 'outline' : 'default'} disabled={loginUnderWay} onClick={() => actions.logIn(account)}>
          <LogInIcon data-icon="inline-start" />
          {loggedIn ? 'Log in again' : 'Log in'}
        </Button>
      )}
      <DropdownMenu>
        <Tooltip>
          <TooltipTrigger render={<DropdownMenuTrigger render={<Button variant="ghost" size="icon" aria-label={`More for ${account.name}: log out`} />} />}>
            <EllipsisVerticalIcon />
          </TooltipTrigger>
          <TooltipContent>More: log out</TooltipContent>
        </Tooltip>
        <DropdownMenuContent align="end" className="w-44">
          <DropdownMenuGroup>
            <DropdownMenuItem disabled={!canLogOut(account)} onClick={() => actions.logOut(account)}>
              <LogOutIcon />
              Log out
            </DropdownMenuItem>
          </DropdownMenuGroup>
        </DropdownMenuContent>
      </DropdownMenu>
    </>
  )
}

/** The page without its data sources, so every state can be drawn from plain values (tests). */
export function InteractiveView({ status, statusError, account, view, viewError, log, logError, runs, today, checking, tryingNow, actions, onRetryStatus }: InteractiveViewProps) {
  const loginUnderWay = !!status?.login
  const banner = status && account ? interactiveBanner(account, view, status.light, today) : null
  const match = account && runs ? positionMatchWords(account, runs, view?.positions?.rows ?? null, today) : null
  const accountMatch = account ? runs?.broker_matches.find((m) => m.account_id === account.account_id) : undefined
  const cards = runs?.runs ?? []
  return (
    <div className="mx-auto flex w-full max-w-[1280px] flex-col gap-4 p-4">
      <PageHeader
        title="Interactive API"
        description={
          account ? (
            <>
              The broker session, margin, orders and positions of <b className="font-semibold text-foreground">{account.name}</b>, the account picked in the header. Orders
              come only from strategy runs: live runs place theirs here.
            </>
          ) : (
            'The broker session, margin, orders and positions of the client account picked in the header.'
          )
        }
        actions={account ? <Actions account={account} loginUnderWay={loginUnderWay} checking={checking} actions={actions} /> : undefined}
      />
      {!status && !statusError && (
        <div className="flex flex-col gap-4" aria-busy="true" aria-label="Loading">
          <div className="grid gap-4 lg:grid-cols-3">
            <Skeleton className="h-64" />
            <Skeleton className="h-64" />
            <Skeleton className="h-64" />
          </div>
          <Skeleton className="h-40" />
        </div>
      )}
      {!status && <ErrorState error={statusError} what="Could not read the client accounts" onRetry={onRetryStatus} className="w-auto" />}
      {status && !account && <NoAccountCard onOpenAccounts={actions.openAccounts} />}
      {status && account && (
        <>
          {banner && <PageBanner banner={banner} loginUnderWay={loginUnderWay} tryingNow={tryingNow} onLogIn={() => actions.logIn(account)} onTryNow={() => actions.tryNow(account)} />}
          <div className="grid items-stretch gap-4 lg:grid-cols-3">
            <SessionCard account={account} view={view} status={status} today={today} />
            <MarginCard account={account} view={view} today={today} />
            <MatchCard account={account} words={match} onOpenRun={actions.openRun} />
          </div>
          <OrdersCard account={account} view={view} viewError={viewError} runs={cards} onRetry={actions.retryView} />
          <PositionsCard account={account} view={view} match={accountMatch} runs={cards} />
          <SessionLogCard account={account} rows={log} error={logError} onRetry={actions.retryLog} today={today} />
        </>
      )}
    </div>
  )
}

export function InteractivePage() {
  const qc = useQueryClient()
  const status = useAccounts()
  const [account] = usePickedAccount()
  const accountId = account?.account_id ?? null
  const view = useBrokerView(accountId)
  const log = useAccountLog(accountId)
  const runs = useRuns()
  const today = useToday()
  const [checking, setChecking] = useState(false)
  const [tryingNow, setTryingNow] = useState(false)
  const accounts = routeOf('/accounts')

  /** A read asked for now: the button waits for it to end, then the view is asked for again. */
  const readNow = async (a: AccountView, read: (id: string) => Promise<null>, setBusy: (busy: boolean) => void, what: string) => {
    setBusy(true)
    try {
      await read(a.account_id)
    } catch (error) {
      failed(what, error)
    } finally {
      setBusy(false)
      void qc.invalidateQueries({ queryKey: brokerViewKey(a.account_id) })
    }
  }

  return (
    <InteractiveView
      status={status.data}
      statusError={status.error}
      account={status.data ? account : null}
      view={view.data}
      viewError={view.error}
      log={log.data}
      logError={log.error}
      runs={runs.data}
      today={today}
      checking={checking}
      tryingNow={tryingNow}
      onRetryStatus={() => void status.refetch()}
      actions={{
        checkMargin: (a) => void readNow(a, engine.checkMargin, setChecking, `Could not check ${a.name}’s margin`),
        tryNow: (a) => void readNow(a, engine.refreshNow, setTryingNow, `Could not refresh ${a.name}`),
        logIn: (a) => void logIn(qc, a),
        logOut: accountDialog.logOut,
        openAccounts: accounts ? () => workspace.open('/accounts') : undefined,
        openRun: (runId) => workspace.openLink(`/running?run=${runId}`),
        retryView: () => void view.refetch(),
        retryLog: () => void log.refetch(),
      }}
    />
  )
}
