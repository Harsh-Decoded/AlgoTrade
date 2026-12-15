// The client account dialogs, in the shell so that they work from any page (brief ALG-6 part 6a, approved preview of
// Client accounts): Add, Edit and Link again, the login under way, its end, and Unlink. What shows follows the
// engine's status for the login the dialog started (lib/engine/accounts.ts): waiting for the broker's page, a dealer
// key's client choice, logged in, or refused and cancelled with the form as typed.
import { useQueryClient, type QueryClient } from '@tanstack/react-query'
import { EngineError, engine, type AccountForm } from '@/lib/engine/api'
import { acceptAccounts, useAccounts } from '@/lib/engine/accounts'
import type { AccountView, AccountsStatus } from '@/lib/engine/types'
import { useToday } from '@/hooks/use-today'
import { toast } from '@/lib/toast'
import { workspace } from '@/workspace/controller'
import { routeOf } from '@/workspace/pages'
import { AccountFormDialog } from './AccountFormDialog'
import { accountDialog, useAccountDialog, type FormError, type FormField } from './dialogState'
import { DoneDialog, LoginDialog, OutcomeDialog, UnlinkDialog } from './LoginDialogs'

/** The engine's refusal codes that belong to one field of the form (the rest show under the form). */
const FIELD_OF: Record<string, FormField> = {
  'accounts.invalid_name': 'name',
  'accounts.name_taken': 'name',
  'accounts.invalid_server': 'server',
  'accounts.invalid_key': 'key',
  'accounts.key_in_use': 'key',
  'accounts.invalid_secret': 'secret',
  'accounts.invalid_return_url': 'returnUrl',
}

/** A failed action: what failed, the engine's words and the trace id (standard 9.10). */
export function failed(what: string, error: unknown) {
  const body = error instanceof EngineError ? `${error.problem.detail} (trace id ${error.problem.trace_id})` : error instanceof Error ? error.message : String(error)
  toast.push({ tone: 'bad', title: what, body })
}

function formError(error: unknown): FormError {
  if (error instanceof EngineError) return { field: FIELD_OF[error.problem.code] ?? null, detail: error.problem.detail, code: error.problem.code, traceId: error.problem.trace_id }
  return { field: null, detail: error instanceof Error ? error.message : String(error), code: 'desktop.failed', traceId: null }
}

/** "Log in" with the saved keys: the login window opens and the dialog waits for it. */
export async function logIn(qc: QueryClient, account: Pick<AccountView, 'account_id' | 'name'>) {
  try {
    const status = await engine.logInAccount(account.account_id)
    acceptAccounts(qc, status)
    if (status.login) accountDialog.loggingIn(account.account_id, account.name, status.login.login_id)
  } catch (error) {
    failed(`Could not log in to ${account.name}`, error)
  }
}

/** "Log out" (rule B4): the API session ends at the broker and leaves the key store. */
export async function logOut(qc: QueryClient, account: Pick<AccountView, 'account_id' | 'name'>) {
  try {
    acceptAccounts(qc, await engine.logOutAccount(account.account_id))
    toast.push({ tone: 'info', title: `${account.name} logged out`, body: 'The API session ended at the broker and was removed from the key store. Log in again to trade on it.' })
  } catch (error) {
    failed(`Could not log out of ${account.name}`, error)
  }
}

/** The login the form started, read from the status: still under way, or how it ended. */
function loginOf(status: AccountsStatus | undefined, loginId: string | null) {
  if (!status || !loginId) return { login: null, outcome: null }
  return {
    login: status.login?.login_id === loginId ? status.login : null,
    outcome: status.last_login?.login_id === loginId ? status.last_login : null,
  }
}

export function AccountDialogs() {
  const qc = useQueryClient()
  const status = useAccounts().data
  const state = useAccountDialog()
  const today = useToday()
  if (state.kind === 'closed' || !status) return null
  const accept = (s: AccountsStatus) => acceptAccounts(qc, s)
  const cancel = async (loginId: string) => {
    try {
      accept(await engine.cancelLogin(loginId))
    } catch (error) {
      failed('Could not cancel the login', error)
    }
  }
  const showWindow = (loginId: string) => void engine.showLoginWindow(loginId).catch((error: unknown) => failed('Could not show the login window', error))
  const pick = async (loginId: string, code: string) => {
    try {
      accept(await engine.pickClient(loginId, code))
    } catch (error) {
      failed('Could not save the client', error)
    }
  }
  const openInteractive = routeOf('/interactive')
    ? () => {
        accountDialog.close()
        workspace.open('/interactive')
      }
    : undefined

  if (state.kind === 'unlink')
    return (
      <UnlinkDialog
        name={state.accountName}
        onCancel={accountDialog.close}
        onUnlink={async () => {
          try {
            accept(await engine.unlinkAccount(state.accountId))
            accountDialog.close()
          } catch (error) {
            failed(`Could not unlink ${state.accountName}`, error)
          }
        }}
      />
    )

  const { login, outcome } = loginOf(status, state.loginId)
  if (login) return <LoginDialog login={login} onShowWindow={() => showWindow(login.login_id)} onCancel={() => cancel(login.login_id)} onPick={(code) => pick(login.login_id, code)} />
  if (outcome?.result.result === 'logged_in')
    return <DoneDialog outcome={outcome} today={today} keyStore={status.key_store.kind} onOpen={openInteractive} onDone={accountDialog.close} />

  if (state.kind === 'log_in') {
    if (!outcome) return null
    return (
      <OutcomeDialog
        outcome={outcome}
        onClose={accountDialog.close}
        onTryAgain={() => void logIn(qc, { account_id: state.accountId, name: state.accountName })}
      />
    )
  }

  const submit = async (values: AccountForm) => {
    try {
      const started =
        state.mode === 'add'
          ? await engine.addAccount(values)
          : state.mode === 'link_again'
            ? await engine.linkAccountAgain(state.accountId ?? '', values)
            : await engine.editAccount(state.accountId ?? '', values)
      accept(started)
      const loginId = started.login && (state.mode === 'add' || started.login.account_id === state.accountId) ? started.login.login_id : null
      if (loginId) accountDialog.update({ loginId, error: null })
      else {
        accountDialog.close()
        toast.push({ tone: 'info', title: `${values.name} saved`, body: 'The new name and return URL are in use.' })
      }
    } catch (error) {
      accountDialog.update({ loginId: null, error: formError(error) })
    }
  }
  return (
    <AccountFormDialog
      mode={state.mode}
      accountName={state.accountName}
      clientCode={state.clientCode}
      values={state.values}
      keyStore={status.key_store}
      error={state.error}
      outcome={outcome}
      onChange={(values) => accountDialog.update({ values })}
      onSubmit={submit}
      onCancel={accountDialog.close}
    />
  )
}
