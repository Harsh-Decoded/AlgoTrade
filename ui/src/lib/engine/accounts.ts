// Client accounts' data (brief ALG-6 part 6a): the service's status (accounts, the login under way, how the latest
// login ended, the Broker light), the account history and today's session log. The status and log are read once the
// engine runs, then kept current by engine events (lib/engine/live.ts): the status arrives whole with every change and
// a log line is added on top; the history is read again whenever the status changes. Also the header's picked
// account, kept on this computer.
import { useQuery, type QueryClient } from '@tanstack/react-query'
import { usePref } from '../prefs'
import { engine } from './api'
import { useAppState } from './app'
import type { AccountView, AccountsStatus, SessionLogRow } from './types'

export const ACCOUNTS_KEY = ['engine', 'accounts'] as const
export const ACCOUNTS_HISTORY_KEY = ['engine', 'accounts-history'] as const
export const ACCOUNTS_LOG_KEY = ['engine', 'accounts-log'] as const

/** Log lines kept in the window, as many as the engine sends at most. */
const LOG_ROWS = 500

const useRunning = () => useAppState()?.state === 'running'

/** The client accounts status (or a part of it); undefined until it has loaded. */
export function useAccounts<T = AccountsStatus>(select?: (s: AccountsStatus) => T) {
  return useQuery({
    queryKey: ACCOUNTS_KEY,
    queryFn: async ({ client }) => newerAccounts(client.getQueryData<AccountsStatus>(ACCOUNTS_KEY), await engine.accounts()),
    enabled: useRunning(),
    staleTime: Infinity,
    retry: false,
    select,
  })
}

/** The account history from the audit log, newest first. */
export function useAccountsHistory() {
  return useQuery({ queryKey: ACCOUNTS_HISTORY_KEY, queryFn: () => engine.accountsHistory(), enabled: useRunning(), staleTime: Infinity, retry: false })
}

/** Today's broker session log, newest first. */
export function useAccountsLog() {
  return useQuery({ queryKey: ACCOUNTS_LOG_KEY, queryFn: () => engine.accountsLog(), enabled: useRunning(), staleTime: Infinity, retry: false })
}

/** The newer of the status on screen and one that just arrived (the higher revision wins, as for Market Data). */
export function newerAccounts(shown: AccountsStatus | undefined, arrived: AccountsStatus): AccountsStatus {
  return shown && shown.revision >= arrived.revision ? shown : arrived
}

/** A status from the engine (an event or a command's answer): shown when it is newer; the history is read again. */
export function acceptAccounts(qc: QueryClient, status: AccountsStatus) {
  const shown = qc.getQueryData<AccountsStatus>(ACCOUNTS_KEY)
  if (newerAccounts(shown, status) === shown) return
  qc.setQueryData(ACCOUNTS_KEY, status)
  void qc.invalidateQueries({ queryKey: ACCOUNTS_HISTORY_KEY })
}

/** The log with a new line on top; the same line twice changes nothing. */
export function withSessionRow(rows: SessionLogRow[], row: SessionLogRow): SessionLogRow[] {
  if (rows.some((r) => r.event_id === row.event_id)) return rows
  return [row, ...rows].slice(0, LOG_ROWS)
}

export function acceptAccountsLogRow(qc: QueryClient, row: SessionLogRow) {
  const rows = qc.getQueryData<SessionLogRow[]>(ACCOUNTS_LOG_KEY)
  if (rows) qc.setQueryData(ACCOUNTS_LOG_KEY, withSessionRow(rows, row))
}

/** After a missed event: everything client accounts show is read again. */
export function reloadAccounts(qc: QueryClient) {
  void qc.invalidateQueries({ queryKey: ACCOUNTS_KEY })
  void qc.invalidateQueries({ queryKey: ACCOUNTS_HISTORY_KEY })
  void qc.invalidateQueries({ queryKey: ACCOUNTS_LOG_KEY })
}

const isText = (v: unknown): v is string => typeof v === 'string'

/** The linked accounts, which the header's picker offers. */
export const linkedAccounts = (accounts: AccountView[]) => accounts.filter((a) => a.state.state !== 'unlinked')

/**
 * The account the header picks (rule A2): the saved choice while that account is linked, else the first linked one.
 * The other pages show this account; the Dashboard shows all of them.
 */
export function pickedAccount(accounts: AccountView[], saved: string): AccountView | null {
  const linked = linkedAccounts(accounts)
  return linked.find((a) => a.account_id === saved) ?? linked[0] ?? null
}

/** The picked account and its setter. */
export function usePickedAccount(): [AccountView | null, (accountId: string) => void] {
  const [saved, setSaved] = usePref<string>('accounts.picked', '', isText)
  const accounts = useAccounts((s) => s.accounts).data ?? []
  return [pickedAccount(accounts, saved), (accountId) => setSaved(accountId)]
}
