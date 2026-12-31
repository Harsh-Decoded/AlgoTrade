// "Add a client account", "Edit CLIENT-04" and "Link CLIENT-04 again" (approved preview, states Add account, Login
// refused, Login cancelled and Edit; rules A3, A6-A9, B2 and B7). Edit also holds the account's live trading details:
// the algo ID and category its live orders carry, or that the broker needs none (brief ALG-9 D1; live preview, Edit).
// The engine checks the details, then the login starts; the key and secret are kept only once that login works. A
// refusal of a field shows under it; the broker's refusal, or a cancelled login, shows under the form with the details
// still typed. With an http:// server typed, an amber line says what goes unencrypted, in place of the field's help text
// (brief ALG-11 rule H4). Beside the server sits the account's API version, which every host lookup of its logins sends
// (brief ALG-12; preview docs/design/screens/client-accounts v2): a host lookup the broker refuses marks both.
// Under the key and secret, "Log in with" picks how the account logs in (brief ALG-13 W1-W9; preview client-accounts
// v3): with the key and secret, the session asked for straight away, or on the broker's page in the login window; the
// Return URL, with the note that the app cannot read that page's answer yet (K-57), shows only for the page. With the
// key and secret, the switch "Log in by itself" sits under it (brief ALG-25 J11; preview client-accounts v4).
import { useState, type FormEvent, type ReactNode } from 'react'
import { CheckIcon, CircleXIcon, EyeIcon, EyeOffIcon, GlobeIcon, InfoIcon, KeyRoundIcon, LockIcon, LogInIcon, ServerIcon, ShieldCheckIcon, TagIcon, TriangleAlertIcon } from 'lucide-react'
import { Alert, AlertDescription } from '@/components/ui/alert'
import { Button } from '@/components/ui/button'
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog'
import { Field, FieldContent, FieldDescription, FieldError, FieldGroup, FieldLabel, FieldLegend, FieldSet, FieldTitle } from '@/components/ui/field'
import { InputGroup, InputGroupAddon, InputGroupButton, InputGroupInput } from '@/components/ui/input-group'
import { Input } from '@/components/ui/input'
import { NativeSelect, NativeSelectOption } from '@/components/ui/native-select'
import { RadioGroup, RadioGroupItem } from '@/components/ui/radio-group'
import { Spinner } from '@/components/ui/spinner'
import { Switch } from '@/components/ui/switch'
import { cancelledWords, sentence } from '@/components/app/accountWords'
import { CheckboxLabel } from '@/components/app/form'
import { PlainHttpWarning, TRAVELS, isPlainHttp } from '@/components/app/serverAddress'
import { DangerAlert, WarningAlert } from '@/components/app/surfaces'
import { brand } from '@/lib/brand'
import type { AccountForm, AlgoForm } from '@/lib/engine/api'
import type { AccountsStatus, LoginMethod, LoginOutcome } from '@/lib/engine/types'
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

/** A login that failed: its first sentence ("Login refused.") in bold, then the rest and the trace id. */
function FailedMessage({ detail, traceId }: { detail: string; traceId: string | null }) {
  const [first, ...rest] = detail.split(/(?<=\.) /)
  return (
    <DangerAlert role="alert">
      <CircleXIcon />
      <AlertDescription>
        <span>
          <b>{first}</b> {rest.join(' ')}{' '}
          {traceId && (
            <span className="text-muted-foreground">
              Trace id <span className="font-mono">{traceId}</span>
            </span>
          )}
        </span>
      </AlertDescription>
    </DangerAlert>
  )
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
  return <FailedMessage detail={r.detail} traceId={r.trace_id} />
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

/** What a failed login marks on the form: a refused key or secret marks both, as the broker cannot say which one is
 *  wrong; a refused host lookup marks the server and the API version, the two it sends (brief ALG-12 V7). The refusal
 *  comes as the login's outcome, or straight from Log in when the first host lookup is refused. */
export function refusalMarks(error: FormError | null, outcome: LoginOutcome | null): { keys: boolean; serverRow: boolean } {
  const code = outcome ? (outcome.result.result === 'failed' ? outcome.result.code : null) : (error?.code ?? null)
  return { keys: code === 'accounts.login_refused', serverRow: code === 'accounts.host_lookup_refused' }
}

export type ServerRowProps = {
  mode: FormMode
  server: string
  apiVersion: string
  /** how the account logs in: the amber line of an http:// server names the login page only for the page (ALG-13 W5) */
  loginMethod: LoginMethod
  onServerChange: (v: string) => void
  onApiVersionChange: (v: string) => void
  disabled: boolean
  serverError?: string
  apiVersionError?: string
  /** the broker refused the host lookup, which sends these two (brief ALG-12 V7): both are marked */
  refused?: boolean
}

/** The Interactive API server (rule A3) and, beside it, the API version its logins send (brief ALG-12 V1-V5), with their
 *  help texts while adding. With http:// typed, in Add, Edit and Link again alike, the amber line of what goes
 *  unencrypted runs under the whole row, in place of the server's help text (brief ALG-11 rule H4). */
export function ServerRow({ mode, server, apiVersion, loginMethod, onServerChange, onApiVersionChange, disabled, serverError, apiVersionError, refused = false }: ServerRowProps) {
  const plain = isPlainHttp(server)
  return (
    <div className="flex flex-col gap-2">
      <div className="grid gap-3.5 sm:grid-cols-[minmax(0,1fr)_11rem]">
        <TextField
          id="account-server"
          label="Interactive API server"
          icon={<ServerIcon />}
          placeholder="https://your-broker-server"
          value={server}
          onChange={onServerChange}
          disabled={disabled}
          error={serverError}
          invalid={refused}
          help={mode === 'add' && !plain ? 'From your broker, with the Interactive API key.' : undefined}
        />
        <TextField
          id="account-api-version"
          label="API version"
          icon={<TagIcon />}
          placeholder="None: sent without one"
          value={apiVersion}
          onChange={onApiVersionChange}
          disabled={disabled}
          error={apiVersionError}
          invalid={refused}
          help={mode === 'add' ? 'From your broker. Leave it empty to send none.' : undefined}
        />
      </div>
      {plain && !serverError && <PlainHttpWarning travels={loginMethod === 'key_and_secret' ? TRAVELS.interactiveKeys : TRAVELS.interactive} />}
    </div>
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

/** The two ways an account logs in (brief ALG-13 W1), as "Log in with" shows them; `product` is the app's name. */
const LOGIN_METHODS: { method: LoginMethod; title: string; line: (product: string) => string }[] = [
  { method: 'key_and_secret', title: 'Key and secret', line: (product) => `${product} logs in with the key and secret. No login page.` },
  { method: 'broker_page', title: 'Broker’s login page', line: () => 'You type your user ID, password and TOTP on the broker’s own page.' },
]

/** "Log in with" (brief ALG-13 W1, W2): two choices side by side, under the key and secret. */
export function LoginMethodField({ value, onChange, disabled }: { value: LoginMethod; onChange: (method: LoginMethod) => void; disabled: boolean }) {
  return (
    <FieldSet>
      <FieldLegend variant="label">Log in with</FieldLegend>
      <RadioGroup value={value} onValueChange={(v) => onChange(v as LoginMethod)} aria-label="Log in with" className="gap-2 sm:grid-cols-2">
        {LOGIN_METHODS.map((m) => (
          <FieldLabel key={m.method} htmlFor={`login-method-${m.method}`}>
            <Field orientation="horizontal">
              <RadioGroupItem value={m.method} id={`login-method-${m.method}`} disabled={disabled} />
              <FieldContent>
                <FieldTitle>{m.title}</FieldTitle>
                <FieldDescription className="text-xs">{m.line(brand.product)}</FieldDescription>
              </FieldContent>
            </Field>
          </FieldLabel>
        ))}
      </RadioGroup>
    </FieldSet>
  )
}

/** "Log in by itself" (brief ALG-25 J11, PICK 156), under "Log in with": whether the app makes the account's logins; a
 *  login on the broker's page has no switch. */
export function LogInByItselfField({ value, loginMethod, onChange, disabled }: { value: boolean; loginMethod: LoginMethod; onChange: (on: boolean) => void; disabled: boolean }) {
  if (loginMethod === 'broker_page') return <FieldDescription>No switch: this login needs you, with your password and TOTP.</FieldDescription>
  return (
    <FieldLabel htmlFor="account-log-in-by-itself">
      <Field orientation="horizontal">
        <Switch id="account-log-in-by-itself" checked={value} onCheckedChange={onChange} disabled={disabled} aria-label="Log in by itself" />
        <FieldContent>
          <FieldTitle>Log in by itself</FieldTitle>
          <FieldDescription className="text-xs">
            {value
              ? `On trading days at 08:25 IST, when you open ${brand.product} later in the day, and again when the broker ends the session.`
              : 'You press Log in each trading morning before 09:15 IST, and again when the broker ends the session. Reminders as today.'}
          </FieldDescription>
        </FieldContent>
      </Field>
    </FieldLabel>
  )
}

/** Under the Return URL when the broker's page is picked (brief ALG-13 W9, PICK 149). */
export function PageNote() {
  return (
    <WarningAlert role="note">
      <TriangleAlertIcon />
      <AlertDescription>
        For a key your broker registered as its third-party (OAuth) app. Not finished: {brand.product} cannot read this page’s answer yet (K-57).
      </AlertDescription>
    </WarningAlert>
  )
}

/** What the form shows, asks for and says with each way to log in (brief ALG-13 W2, W5, W7, W9): the Return URL, and
 *  its note, only for the broker's page; the description, the footer line and the busy button say what Log in does. */
export function formParts(mode: FormMode, loginMethod: LoginMethod, accountName: string) {
  const page = loginMethod === 'broker_page'
  const typed: (keyof AccountForm & FormField)[] = mode === 'edit' ? ['name', 'server'] : mode === 'link_again' ? ['server', 'key', 'secret'] : ['name', 'server', 'key', 'secret']
  const details = 'Enter the Interactive API details your broker gave you (not the Market Data ones).'
  return {
    returnUrl: page,
    needed: page ? [...typed, 'returnUrl' as const] : typed,
    description:
      mode === 'edit'
        ? `A new name, API version, way to log in, return URL or live trading detail is saved straight away. A new server, key or secret needs a new login; until it works, ${accountName} keeps its current keys and session.`
        : page
          ? `${details} Logging in opens the broker’s own page, where you type your user ID, password and TOTP.`
          : `${details} With the key and secret, Log in asks your broker for the session straight away.`,
    footer: mode === 'edit' ? null : page ? 'Opens your broker’s login page in a login window.' : 'Logs in with the key and secret: no login page.',
    busy: mode === 'edit' ? 'Saving' : page ? 'Opening the broker’s page' : 'Logging in',
  }
}

export function AccountFormDialog({ mode, accountName, clientCode, values, algo = null, onAlgoChange, keyStore, error, outcome, onChange, onSubmit, onCancel }: AccountFormProps) {
  const [busy, setBusy] = useState(false)
  const [missing, setMissing] = useState<Partial<Record<FormField, string>>>({})
  const editing = mode === 'edit'
  const parts = formParts(mode, values.loginMethod, accountName)
  const page = parts.returnUrl
  const noKeyStore = keyStore.problem !== null
  const set = (field: keyof AccountForm) => (v: string) => {
    onChange({ ...values, [field]: v })
    if (v.trim()) setMissing((m) => ({ ...m, [field]: undefined }))
  }
  const marks = refusalMarks(error, outcome)
  const fieldError = (field: FormField) => missing[field] ?? (error?.field === field ? error.detail : undefined)

  const submit = async (e: FormEvent) => {
    e.preventDefault()
    if (busy) return
    const trimmed: AccountForm = {
      ...values,
      name: values.name.trim(),
      server: values.server.trim(),
      apiVersion: values.apiVersion.trim(),
      key: values.key.trim(),
      returnUrl: values.returnUrl.trim(),
    }
    const empty: Partial<Record<FormField, string>> = {}
    for (const field of parts.needed) if (!trimmed[field]) empty[field] = EMPTY[field]
    setMissing(empty)
    if (Object.keys(empty).length) return
    setBusy(true)
    try {
      await onSubmit(trimmed)
    } finally {
      setBusy(false)
    }
  }

  return (
    <Dialog open onOpenChange={(open) => !open && !busy && onCancel()}>
      <DialogContent className="sm:max-w-xl" showCloseButton={false}>
        <form onSubmit={(e) => void submit(e)} noValidate className="flex flex-col gap-4">
          <DialogHeader>
            <DialogTitle>{TITLE[mode](accountName)}</DialogTitle>
            <DialogDescription>{parts.description}</DialogDescription>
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
            <ServerRow
              mode={mode}
              server={values.server}
              apiVersion={values.apiVersion}
              loginMethod={values.loginMethod}
              onServerChange={set('server')}
              onApiVersionChange={set('apiVersion')}
              disabled={busy}
              serverError={fieldError('server')}
              apiVersionError={fieldError('apiVersion')}
              refused={marks.serverRow}
            />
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
                invalid={marks.keys}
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
                invalid={marks.keys}
                secret
              />
            </div>
            <LoginMethodField value={values.loginMethod} onChange={(loginMethod) => onChange({ ...values, loginMethod })} disabled={busy} />
            <LogInByItselfField value={values.logInByItself} loginMethod={values.loginMethod} onChange={(logInByItself) => onChange({ ...values, logInByItself })} disabled={busy} />
            {page && (
              <>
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
                <PageNote />
              </>
            )}
            {editing && algo && onAlgoChange && <LiveTradingFields accountName={accountName} algo={algo} onChange={onAlgoChange} error={fieldError('algo')} disabled={busy} />}
          </FieldGroup>
          {outcome ? (
            <OutcomeMessage outcome={outcome} />
          ) : marks.serverRow && error ? (
            <FailedMessage detail={error.detail} traceId={error.traceId} />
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
                {keyStoreWords(keyStore.kind)}
                {page && ` Your password and TOTP are typed only on the broker’s page; ${brand.product} never reads or keeps them.`}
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
            {parts.footer && <span className="mr-auto text-muted-foreground">{parts.footer}</span>}
            <Button type="button" variant="outline" disabled={busy} onClick={onCancel}>
              Cancel
            </Button>
            <Button type="submit" disabled={busy || noKeyStore}>
              {busy ? <Spinner data-icon="inline-start" /> : editing ? <CheckIcon data-icon="inline-start" /> : <LogInIcon data-icon="inline-start" />}
              {busy ? parts.busy : editing ? 'Save' : 'Log in'}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  )
}
