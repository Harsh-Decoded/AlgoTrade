// "Add a client account", "Edit CLIENT-04" and "Link CLIENT-04 again" (approved preview, states Add account, Login
// refused, Login cancelled and Edit; rules A3, A6-A9, B2 and B7). Edit also holds the account's live trading details:
// the algo ID and category its live orders carry, or that the broker needs none (brief ALG-9 D1; live preview, Edit). The engine checks the details, then the login window
// opens on the broker's page; the key and secret are kept only once that login works. A refusal of a field shows under
// it; the broker's refusal, or a cancelled login, shows under the form with the details still typed. With an http://
// server typed, an amber line says what goes unencrypted, in place of the field's help text (brief ALG-11 rule H4).
import { useState, type FormEvent, type ReactNode } from 'react'
import { CheckIcon, CircleXIcon, EyeIcon, EyeOffIcon, GlobeIcon, InfoIcon, KeyRoundIcon, LockIcon, LogInIcon, ServerIcon, ShieldCheckIcon, TriangleAlertIcon } from 'lucide-react'
import { Alert, AlertDescription } from '@/components/ui/alert'
import { Button } from '@/components/ui/button'
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog'
import { Field, FieldDescription, FieldError, FieldGroup, FieldLabel } from '@/components/ui/field'
import { InputGroup, InputGroupAddon, InputGroupButton, InputGroupInput } from '@/components/ui/input-group'
import { Input } from '@/components/ui/input'
import { NativeSelect, NativeSelectOption } from '@/components/ui/native-select'
import { Spinner } from '@/components/ui/spinner'
import { cancelledWords, sentence } from '@/components/app/accountWords'
import { CheckboxLabel } from '@/components/app/form'
import { PlainHttpWarning, TRAVELS, isPlainHttp } from '@/components/app/serverAddress'
import { DangerAlert, WarningAlert } from '@/components/app/surfaces'
import { brand } from '@/lib/brand'
import type { AccountForm, AlgoForm } from '@/lib/engine/api'
import type { AccountsStatus, LoginOutcome } from '@/lib/engine/types'
import type { FormError, FormField, FormMode } from '@/lib/accountDialog'

const TITLE: Record<FormMode, (name: string) => string> = {
  add: () => 'Add a client account',
  edit: (name) => `Edit ${name}`,
  link_again: (name) => `Link ${name} again`,
}

const EMPTY: Partial<Record<FormField, string>> = {
  name: 'Give the account a name, such as CLIENT-04.',
  server: 'Enter the Interactive API server address your broker gave you.',
  key: 'Enter the Interactive API key (app key).',
  secret: 'Enter the secret key.',
  returnUrl: 'Enter the return URL registered with the key, or keep the suggested one.',
}

/** Where the key and secret go, in words (rule A4). */
function keyStoreWords(kind: AccountsStatus['key_store']['kind']): string {
  return kind === 'memory'
    ? 'Development setting: the key, secret and session are kept in memory only and forgotten when the app closes.'
    : 'The key and secret go to this computer’s key store, and only once the login works.'
}

/** How the latest login from this form ended, if it did not work: the broker's words or why it was cancelled. */
export function OutcomeMessage({ outcome }: { outcome: LoginOutcome }) {
  const r = outcome.result
  if (r.result === 'cancelled')
    return (
      <WarningAlert role="status">
        <TriangleAlertIcon />
        <AlertDescription>
          <span>
            <b>Login cancelled.</b> {cancelledWords(r.reason)}
          </span>
        </AlertDescription>
      </WarningAlert>
    )
  if (r.result !== 'failed') return null
  const [first, ...rest] = r.detail.split(/(?<=\.) /)
  return (
    <DangerAlert role="alert">
      <CircleXIcon />
      <AlertDescription>
        <span>
          <b>{first}</b> {rest.join(' ')} <span className="text-muted-foreground">Trace id <span className="font-mono">{r.trace_id}</span></span>
        </span>
      </AlertDescription>
    </DangerAlert>
  )
}

function TextField({
  id,
  label,
  icon,
  value,
  onChange,
  error,
  help,
  note,
  placeholder,
  mono = true,
  disabled,
  secret,
  invalid = false,
}: {
  id: string
  label: string
  icon?: ReactNode
  value: string
  onChange: (v: string) => void
  error?: string
  help?: ReactNode
  /** shown under the field in place of its help text, such as the amber line of an http:// server */
  note?: ReactNode
  placeholder?: string
  mono?: boolean
  disabled?: boolean
  secret?: boolean
  /** marked red without a message of its own (the message is under the form) */
  invalid?: boolean
}) {
  const [shown, setShown] = useState(false)
  const bad = !!error || invalid
  return (
    <Field data-invalid={bad}>
      <FieldLabel htmlFor={id}>{label}</FieldLabel>
      <InputGroup>
        {icon && <InputGroupAddon>{icon}</InputGroupAddon>}
        <InputGroupInput
          id={id}
          className={mono && !secret ? 'font-mono' : undefined}
          type={secret && !shown ? 'password' : 'text'}
          placeholder={placeholder}
          autoComplete="off"
          spellCheck={false}
          value={value}
          disabled={disabled}
          aria-invalid={bad}
          onChange={(e) => onChange(e.target.value)}
        />
        {secret && (
          <InputGroupAddon align="inline-end">
            <InputGroupButton size="icon-xs" aria-label={shown ? 'Hide the secret' : 'Show the secret'} aria-pressed={shown} onClick={() => setShown((v) => !v)}>
              {shown ? <EyeIcon /> : <EyeOffIcon />}
            </InputGroupButton>
          </InputGroupAddon>
        )}
      </InputGroup>
      {error ? <FieldError>{error}</FieldError> : (note ?? (help && <FieldDescription>{help}</FieldDescription>))}
    </Field>
  )
}

export type AccountFormProps = {
  mode: FormMode
  accountName: string
  clientCode: string
  values: AccountForm
  /** Edit's live trading details; `null` while adding or linking again */
  algo?: AlgoForm | null
  onAlgoChange?: (algo: AlgoForm) => void
  keyStore: AccountsStatus['key_store']
  /** the refusal of the details before any login started */
  error: FormError | null
  /** how the latest login from this form ended, when it did not work */
  outcome: LoginOutcome | null
  onChange: (values: AccountForm) => void
  onSubmit: (values: AccountForm) => Promise<void>
  onCancel: () => void
}

/** The Interactive API server field (rule A3): its help text while adding and, with http:// typed, in Add, Edit and Link
 *  again alike, the amber line of what goes unencrypted in its place (brief ALG-11 rule H4). */
export function ServerField({ mode, value, onChange, disabled, error }: { mode: FormMode; value: string; onChange: (v: string) => void; disabled: boolean; error?: string }) {
  return (
    <TextField
      id="account-server"
      label="Interactive API server"
      icon={<ServerIcon />}
      placeholder="https://your-broker-server"
      value={value}
      onChange={onChange}
      disabled={disabled}
      error={error}
      help={mode === 'add' ? 'From your broker, with the Interactive API key.' : undefined}
      note={isPlainHttp(value) ? <PlainHttpWarning travels={TRAVELS.interactive} /> : undefined}
    />
  )
}

/** Edit's Live trading section (brief ALG-9 D1): the algo ID and category from the broker, or the box when it needs none. */
function LiveTradingFields({ accountName, algo, onChange, error, disabled }: { accountName: string; algo: AlgoForm; onChange: (algo: AlgoForm) => void; error?: string; disabled: boolean }) {
  return (
    <div className="flex flex-col gap-3">
      <span className="text-sm font-medium">Live trading</span>
      <div className="grid gap-3.5 sm:grid-cols-2">
        <TextField id="account-algo-id" label="Algo ID" value={algo.id} onChange={(id) => onChange({ ...algo, id })} disabled={disabled || algo.notNeeded} error={error} help="From your broker" />
        <TextField id="account-algo-category" label="Algo category" value={algo.category} onChange={(category) => onChange({ ...algo, category })} disabled={disabled || algo.notNeeded} help="From your broker" />
      </div>
      <div>
        <CheckboxLabel checked={algo.notNeeded} disabled={disabled} onChange={(notNeeded) => onChange(notNeeded ? { id: '', category: '', notNeeded } : { ...algo, notNeeded })}>
          My broker needs no algo ID for these orders
        </CheckboxLabel>
      </div>
      <Alert>
        <InfoIcon />
        <AlertDescription>
          Sent with every live order of {accountName}, as your broker gave them (Q-1). Paper orders never use them. A run can go live on {accountName} once these are set or the box is ticked.
        </AlertDescription>
      </Alert>
    </div>
  )
}

export function AccountFormDialog({ mode, accountName, clientCode, values, algo = null, onAlgoChange, keyStore, error, outcome, onChange, onSubmit, onCancel }: AccountFormProps) {
  const [busy, setBusy] = useState(false)
  const [missing, setMissing] = useState<Partial<Record<FormField, string>>>({})
  const editing = mode === 'edit'
  const noKeyStore = keyStore.problem !== null
  const set = (field: keyof AccountForm) => (v: string) => {
    onChange({ ...values, [field]: v })
    if (v.trim()) setMissing((m) => ({ ...m, [field]: undefined }))
  }
  // the field the engine refused; a refused key or secret marks both (the broker cannot say which one is wrong)
  const refused = outcome?.result.result === 'failed' && outcome.result.code === 'accounts.login_refused'
  const fieldError = (field: FormField) => missing[field] ?? (error?.field === field ? error.detail : undefined)

  const submit = async (e: FormEvent) => {
    e.preventDefault()
    if (busy) return
    const trimmed: AccountForm = { ...values, name: values.name.trim(), server: values.server.trim(), key: values.key.trim(), returnUrl: values.returnUrl.trim() }
    const needed: (keyof AccountForm & FormField)[] = editing ? ['name', 'server', 'returnUrl'] : mode === 'link_again' ? ['server', 'key', 'secret', 'returnUrl'] : ['name', 'server', 'key', 'secret', 'returnUrl']
    const empty: Partial<Record<FormField, string>> = {}
    for (const field of needed) if (!trimmed[field]) empty[field] = EMPTY[field]
    setMissing(empty)
    if (Object.keys(empty).length) return
    setBusy(true)
    try {
      await onSubmit(trimmed)
    } finally {
      setBusy(false)
    }
  }

  const description = editing
    ? `A new name, return URL or live trading detail is saved straight away. A new server, key or secret needs a new login; until it works, ${accountName} keeps its current keys and session.`
    : 'Enter the Interactive API details your broker gave you (not the Market Data ones). Logging in opens the broker’s own page, where you type your user ID, password and TOTP.'
  return (
    <Dialog open onOpenChange={(open) => !open && !busy && onCancel()}>
      <DialogContent className="sm:max-w-xl" showCloseButton={false}>
        <form onSubmit={(e) => void submit(e)} noValidate className="flex flex-col gap-4">
          <DialogHeader>
            <DialogTitle>{TITLE[mode](accountName)}</DialogTitle>
            <DialogDescription>{description}</DialogDescription>
          </DialogHeader>
          <FieldGroup className="gap-3.5">
            <div className="grid gap-3.5 sm:grid-cols-2">
              <Field>
                <FieldLabel htmlFor="account-provider">Provider</FieldLabel>
                <NativeSelect id="account-provider" value="xts" disabled={busy || mode !== 'add'} onChange={() => undefined} className="w-full">
                  <NativeSelectOption value="xts">XTS</NativeSelectOption>
                </NativeSelect>
                <FieldDescription>{mode === 'add' ? 'More providers later.' : 'Fixed for an account.'}</FieldDescription>
              </Field>
              <Field data-invalid={!!fieldError('name')}>
                <FieldLabel htmlFor="account-name">Account name</FieldLabel>
                <Input
                  id="account-name"
                  placeholder="Such as CLIENT-04"
                  autoComplete="off"
                  spellCheck={false}
                  maxLength={32}
                  value={values.name}
                  disabled={busy || mode === 'link_again'}
                  aria-invalid={!!fieldError('name')}
                  onChange={(e) => set('name')(e.target.value)}
                />
                {fieldError('name') ? (
                  <FieldError>{fieldError('name')}</FieldError>
                ) : (
                  mode === 'add' && <FieldDescription>Your name for it, 1 to 32 characters, shown in the header and on every run.</FieldDescription>
                )}
              </Field>
            </div>
            <ServerField mode={mode} value={values.server} onChange={set('server')} disabled={busy} error={fieldError('server')} />
            <div className="grid gap-3.5 sm:grid-cols-2">
              <TextField
                id="account-key"
                label="API key"
                icon={<KeyRoundIcon />}
                placeholder={editing ? 'Saved; type to replace' : 'App key'}
                value={values.key}
                onChange={set('key')}
                disabled={busy}
                error={fieldError('key')}
                invalid={refused}
              />
              <TextField
                id="account-secret"
                label="Secret"
                icon={<LockIcon />}
                placeholder={editing ? 'Saved; type to replace' : 'Secret key'}
                value={values.secret}
                onChange={set('secret')}
                disabled={busy}
                error={fieldError('secret')}
                invalid={refused}
                secret
              />
            </div>
            <TextField
              id="account-return-url"
              label="Return URL"
              icon={<GlobeIcon />}
              value={values.returnUrl}
              onChange={set('returnUrl')}
              disabled={busy}
              error={fieldError('returnUrl')}
              help={
                mode === 'add'
                  ? 'The return URL registered with this key on the broker’s API dashboard. With none registered, keep this one: the app catches the broker’s return before any page loads.'
                  : undefined
              }
            />
            {editing && algo && onAlgoChange && <LiveTradingFields accountName={accountName} algo={algo} onChange={onAlgoChange} error={fieldError('algo')} disabled={busy} />}
          </FieldGroup>
          {outcome ? (
            <OutcomeMessage outcome={outcome} />
          ) : error && !error.field ? (
            <DangerAlert role="alert">
              <CircleXIcon />
              <AlertDescription>
                <span>
                  {error.detail}
                  {error.traceId && (
                    <span className="text-muted-foreground">
                      {' '}
                      Trace id <span className="font-mono">{error.traceId}</span>
                    </span>
                  )}
                </span>
              </AlertDescription>
            </DangerAlert>
          ) : editing ? (
            <Alert>
              <ShieldCheckIcon />
              <AlertDescription>
                <span>
                  The saved key and secret are never shown, here or anywhere else. Client code <span className="font-mono">{clientCode}</span> comes from the login and cannot be
                  typed.
                </span>
              </AlertDescription>
            </Alert>
          ) : (
            <Alert>
              <ShieldCheckIcon />
              <AlertDescription>
                {keyStoreWords(keyStore.kind)} Your password and TOTP are typed only on the broker’s page; {brand.product} never reads or keeps them.
              </AlertDescription>
            </Alert>
          )}
          {noKeyStore && (
            <DangerAlert role="alert">
              <CircleXIcon />
              <AlertDescription>
                {sentence(keyStore.problem ?? '')}. No client account can be added, because the key and secret are never written anywhere else.
              </AlertDescription>
            </DangerAlert>
          )}
          <DialogFooter className="items-center">
            {!editing && <span className="mr-auto text-muted-foreground">Opens your broker’s login page in a login window.</span>}
            <Button type="button" variant="outline" disabled={busy} onClick={onCancel}>
              Cancel
            </Button>
            <Button type="submit" disabled={busy || noKeyStore}>
              {busy ? <Spinner data-icon="inline-start" /> : editing ? <CheckIcon data-icon="inline-start" /> : <LogInIcon data-icon="inline-start" />}
              {busy ? (editing ? 'Saving' : 'Opening the broker’s page') : editing ? 'Save' : 'Log in'}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  )
}
