// Which client account dialog is open (brief ALG-6 part 6a, approved preview of Client accounts; part 6b adds the Log
// out confirmation). The dialogs sit in the shell, so a login can start from the header's picker, the Client accounts
// page or the Interactive API page alike. A login the dialogs started is followed by its id: the engine's status says
// whether it logs in with the key and secret, waits for the broker's page, asks for a dealer key's client, or how it
// ended (brief ALG-13: each account logs in one of the two ways, a new one with the key and secret). The form's values
// stay here while its login runs, so a refused or cancelled login shows the form again as it was typed; they are dropped
// when the dialog closes.
import type { QueryClient } from '@tanstack/react-query'
import { acceptAccounts } from '@/lib/engine/accounts'
import { EngineError, engine, type AccountForm, type AlgoForm } from '@/lib/engine/api'
import type { AccountView } from '@/lib/engine/types'
import { createStore, useStore } from '@/lib/store'
import { toast } from '@/lib/toast'

export type FormMode = 'add' | 'edit' | 'link_again'

/** A refusal of the form's details before any login started: under its field, or under the form. */
export type FormError = { field: FormField | null; detail: string; code: string; traceId: string | null }
export type FormField = 'name' | 'server' | 'apiVersion' | 'key' | 'secret' | 'returnUrl' | 'algo'

export type DialogState =
  | { kind: 'closed' }
  /** Add, Edit or Link again; `loginId` is the latest login started from it; `algo`, Edit's live trading details. */
  | {
      kind: 'form'
      mode: FormMode
      accountId: string | null
      accountName: string
      clientCode: string
      values: AccountForm
      algo: AlgoForm | null
      loginId: string | null
      error: FormError | null
    }
  /** "Log in" with the saved keys. */
  | { kind: 'log_in'; accountId: string; accountName: string; loginId: string }
  /** "Log out" asks first, from Client accounts and from Interactive API alike. */
  | { kind: 'log_out'; accountId: string; accountName: string }
  | { kind: 'unlink'; accountId: string; accountName: string }

/** The return URL the form suggests for a key with none registered (rule B7): a name that can never exist. */
export const SUGGESTED_RETURN_URL = 'https://broker-login.invalid/return'

/** The API version a new account's form starts with (brief ALG-12 V3): the XTS document's request example. */
export const SUGGESTED_API_VERSION = 'interactive_1.0.1'

const store = createStore<DialogState>({ kind: 'closed' })

/** A new account's form: "Log in with" starts on the key and secret (brief ALG-13 W2, PICK 147), with "Log in by itself"
 *  on (brief ALG-25 J11, PICK 156). */
const blank = (): AccountForm => ({
  provider: 'xts',
  name: '',
  server: '',
  apiVersion: SUGGESTED_API_VERSION,
  loginMethod: 'key_and_secret',
  logInByItself: true,
  key: '',
  secret: '',
  returnUrl: SUGGESTED_RETURN_URL,
})

/** A saved account's details as the form's fields; the key and secret are never shown. */
const valuesOf = (a: AccountView): AccountForm => ({
  provider: a.provider,
  name: a.name,
  server: a.server,
  apiVersion: a.api_version ?? '',
  loginMethod: a.login_method,
  logInByItself: a.log_in_by_itself,
  key: '',
  secret: '',
  returnUrl: a.return_url,
})

/** An account's algo ID choice as Edit's fields (brief ALG-9 D1). */
export function algoFormOf(a: AccountView): AlgoForm {
  if (a.algo.choice === 'set') return { id: a.algo.id, category: a.algo.category ?? '', notNeeded: false }
  return { id: '', category: '', notNeeded: a.algo.choice === 'not_needed' }
}

export const accountDialog = {
  get: store.get,
  subscribe: store.subscribe,
  add: () => store.set({ kind: 'form', mode: 'add', accountId: null, accountName: '', clientCode: '', values: blank(), algo: null, loginId: null, error: null }),
  edit: (a: AccountView) =>
    store.set({
      kind: 'form',
      mode: 'edit',
      accountId: a.account_id,
      accountName: a.name,
      clientCode: a.client_code,
      values: valuesOf(a),
      algo: algoFormOf(a),
      loginId: null,
      error: null,
    }),
  linkAgain: (a: AccountView) =>
    store.set({
      kind: 'form',
      mode: 'link_again',
      accountId: a.account_id,
      accountName: a.name,
      clientCode: a.client_code,
      values: valuesOf(a),
      algo: null,
      loginId: null,
      error: null,
    }),
  /** A login with the saved keys has started. */
  loggingIn: (accountId: string, accountName: string, loginId: string) => store.set({ kind: 'log_in', accountId, accountName, loginId }),
  logOut: (a: Pick<AccountView, 'account_id' | 'name'>) => store.set({ kind: 'log_out', accountId: a.account_id, accountName: a.name }),
  unlink: (a: AccountView) => store.set({ kind: 'unlink', accountId: a.account_id, accountName: a.name }),
  /** The form as typed, with the login it started or the refusal of its details. */
  update: (change: Partial<Extract<DialogState, { kind: 'form' }>>) => {
    const now = store.get()
    if (now.kind === 'form') store.set({ ...now, ...change })
  },
  close: () => store.set({ kind: 'closed' }),
}

export function useAccountDialog(): DialogState {
  return useStore(store)
}

/** A failed action: what failed, the engine's words and the trace id (standard 9.10). */
export function failed(what: string, error: unknown) {
  const body = error instanceof EngineError ? `${error.problem.detail} (trace id ${error.problem.trace_id})` : error instanceof Error ? error.message : String(error)
  toast.push({ tone: 'bad', title: what, body })
}

/** "Log in" with the saved keys: the login starts, with the key and secret or in the login window on the broker's page,
 *  and the dialog follows it. */
export async function logIn(qc: QueryClient, account: Pick<AccountView, 'account_id' | 'name'>) {
  try {
    const status = await engine.logInAccount(account.account_id)
    acceptAccounts(qc, status)
    if (status.login) accountDialog.loggingIn(account.account_id, account.name, status.login.login_id)
  } catch (error) {
    failed(`Could not log in to ${account.name}`, error)
  }
}
