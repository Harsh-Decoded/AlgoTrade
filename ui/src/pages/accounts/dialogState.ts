// Which client account dialog is open (brief ALG-6 part 6a, approved preview of Client accounts). The dialogs sit in
// the shell, so a login can start from the header's picker on any page as well as from the Client accounts page. A
// login the dialogs started is followed by its id: the engine's status says whether it waits for the broker's page,
// asks for a dealer key's client, or how it ended. The form's values stay here while its login runs, so a refused or
// cancelled login shows the form again as it was typed; they are dropped when the dialog closes.
import type { AccountForm } from '@/lib/engine/api'
import type { AccountView } from '@/lib/engine/types'
import { createStore, useStore } from '@/lib/store'

export type FormMode = 'add' | 'edit' | 'link_again'

/** A refusal of the form's details before any login started: under its field, or under the form. */
export type FormError = { field: FormField | null; detail: string; code: string; traceId: string | null }
export type FormField = 'name' | 'server' | 'key' | 'secret' | 'returnUrl'

export type DialogState =
  | { kind: 'closed' }
  /** Add, Edit or Link again; `loginId` is the latest login started from it. */
  | { kind: 'form'; mode: FormMode; accountId: string | null; accountName: string; clientCode: string; values: AccountForm; loginId: string | null; error: FormError | null }
  /** "Log in" with the saved keys. */
  | { kind: 'log_in'; accountId: string; accountName: string; loginId: string }
  | { kind: 'unlink'; accountId: string; accountName: string }

/** The return URL the form suggests for a key with none registered (rule B7): a name that can never exist. */
export const SUGGESTED_RETURN_URL = 'https://broker-login.invalid/return'

const store = createStore<DialogState>({ kind: 'closed' })

const blank = (): AccountForm => ({ provider: 'xts', name: '', server: '', key: '', secret: '', returnUrl: SUGGESTED_RETURN_URL })

export const accountDialog = {
  get: store.get,
  subscribe: store.subscribe,
  add: () => store.set({ kind: 'form', mode: 'add', accountId: null, accountName: '', clientCode: '', values: blank(), loginId: null, error: null }),
  edit: (a: AccountView) =>
    store.set({
      kind: 'form',
      mode: 'edit',
      accountId: a.account_id,
      accountName: a.name,
      clientCode: a.client_code,
      values: { provider: a.provider, name: a.name, server: a.server, key: '', secret: '', returnUrl: a.return_url },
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
      values: { provider: a.provider, name: a.name, server: a.server, key: '', secret: '', returnUrl: a.return_url },
      loginId: null,
      error: null,
    }),
  /** A login with the saved keys has started. */
  loggingIn: (accountId: string, accountName: string, loginId: string) => store.set({ kind: 'log_in', accountId, accountName, loginId }),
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
