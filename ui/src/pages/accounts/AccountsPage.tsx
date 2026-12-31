// Client accounts (brief ALG-6 part 6a, approved preview docs/design/screens/client-accounts): the trading accounts
// the app trades for, each with its own Interactive API key and its own daily broker login. Add an account, log in
// each trading morning (with the key and secret, or on the broker's page: brief ALG-13), edit, log out, unlink and link
// again; see how the daily login works and the account history. The dialogs live in the shell (AccountDialogs), so a login can also start from the header.
import { useQueryClient } from '@tanstack/react-query'
import { UserPlusIcon } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { Skeleton } from '@/components/ui/skeleton'
import { PageHeader } from '@/components/app/data'
import { ErrorState } from '@/components/app/states'
import { accountDialog, logIn } from '@/lib/accountDialog'
import { useAccounts, useAccountsHistory, usePickedAccount } from '@/lib/engine/accounts'
import type { AccountsStatus, HistoryRow } from '@/lib/engine/types'
import { useToday } from '@/hooks/use-today'
import { brand } from '@/lib/brand'
import { workspace } from '@/workspace/controller'
import { routeOf } from '@/workspace/pages'
import { AccountBanners, AccountsCard, HistoryCard, HowCard, NoAccountCard, type RowActions } from './cards'

export type AccountsViewProps = {
  status?: AccountsStatus
  history?: HistoryRow[]
  error: unknown
  historyError: unknown
  /** the IST day, "2026-12-15" */
  today: string
  onRetry: () => void
  onRetryHistory: () => void
  onAdd: () => void
  actions: Omit<RowActions, 'loginUnderWay'>
}

/** The page without its data sources, so every state can be drawn from plain values (tests). */
export function AccountsView({ status, history, error, historyError, today, onRetry, onRetryHistory, onAdd, actions }: AccountsViewProps) {
  const any = !!status && status.accounts.length > 0
  const loginUnderWay = !!status?.login
  const noKeyStore = !!status?.key_store.problem
  return (
    <div className="mx-auto flex w-full max-w-[1280px] flex-col gap-4 p-4">
      <PageHeader
        title="Client accounts"
        description={`The trading accounts ${brand.product} trades for: each strategy run trades for one of them. Each account logs in to its broker once per trading day.`}
        actions={
          any ? (
            <Button variant="outline" disabled={loginUnderWay || noKeyStore} onClick={onAdd}>
              <UserPlusIcon data-icon="inline-start" />
              Add account
            </Button>
          ) : undefined
        }
      />
      {!status && !error && (
        <div className="flex flex-col gap-4" aria-busy="true" aria-label="Loading">
          <Skeleton className="h-40" />
          <div className="grid gap-4 lg:grid-cols-2">
            <Skeleton className="h-44" />
            <Skeleton className="h-44" />
          </div>
        </div>
      )}
      {!status && <ErrorState error={error} what="Could not read the client accounts" onRetry={onRetry} className="w-auto" />}
      {status && (
        <>
          <AccountBanners status={status} today={today} onLogIn={actions.logIn} loginUnderWay={loginUnderWay} />
          {any ? <AccountsCard status={status} today={today} actions={{ ...actions, loginUnderWay }} /> : <NoAccountCard onAdd={onAdd} disabled={loginUnderWay || noKeyStore} />}
          <div className="grid items-start gap-4 lg:grid-cols-2">
            <HowCard />
            <HistoryCard rows={history} error={historyError} onRetry={onRetryHistory} />
          </div>
        </>
      )}
    </div>
  )
}

export function AccountsPage() {
  const qc = useQueryClient()
  const status = useAccounts()
  const history = useAccountsHistory()
  const interactive = routeOf('/interactive')
  const [, pickAccount] = usePickedAccount()
  const today = useToday()
  return (
    <AccountsView
      status={status.data}
      history={history.data}
      error={status.error}
      historyError={history.error}
      today={today}
      onRetry={() => void status.refetch()}
      onRetryHistory={() => void history.refetch()}
      onAdd={accountDialog.add}
      actions={{
        logIn: (a) => void logIn(qc, a),
        logOut: accountDialog.logOut,
        edit: accountDialog.edit,
        linkAgain: accountDialog.linkAgain,
        unlink: accountDialog.unlink,
        // the page shows the account the header picks: the row's account becomes the picked one
        open: interactive
          ? (a) => {
              pickAccount(a.account_id)
              workspace.open('/interactive')
            }
          : undefined,
      }}
    />
  )
}
