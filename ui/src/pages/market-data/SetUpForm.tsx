// "Set up Market Data" (approved preview, state Not set up and Login refused; rule K2): provider, server address, API
// key and secret, then "Test and connect". The engine logs in first and keeps the key and secret only if the login
// works; a refusal shows the server's words and the trace id, and nothing is saved. Also used by "Change keys". With
// http:// typed, an amber line says what goes unencrypted, in place of the field's help text (brief ALG-11 rule H4).
import { useState, type FormEvent } from 'react'
import { CircleXIcon, EyeIcon, EyeOffIcon, KeyRoundIcon, LockIcon, PlugZapIcon, ServerIcon, ShieldCheckIcon } from 'lucide-react'
import { Alert, AlertDescription } from '@/components/ui/alert'
import { Button } from '@/components/ui/button'
import { Field, FieldDescription, FieldError, FieldGroup, FieldLabel } from '@/components/ui/field'
import { InputGroup, InputGroupAddon, InputGroupButton, InputGroupInput } from '@/components/ui/input-group'
import { NativeSelect, NativeSelectOption } from '@/components/ui/native-select'
import { Spinner } from '@/components/ui/spinner'
import { PlainHttpWarning, TRAVELS, isPlainHttp } from '@/components/app/serverAddress'
import { DangerAlert } from '@/components/app/surfaces'
import { EngineError } from '@/lib/engine/api'
import type { MarketDataStatus } from '@/lib/engine/types'

export type SetUpValues = { provider: string; server: string; key: string; secret: string }

type FieldName = 'server' | 'key' | 'secret'

/** The engine's refusal codes that belong to one field (the rest show under the form). */
const FIELD_OF: Record<string, FieldName> = {
  'market_data.invalid_server': 'server',
  'market_data.invalid_key': 'key',
  'market_data.invalid_secret': 'secret',
}

const EMPTY: Record<FieldName, string> = {
  server: 'Enter the server address your broker gave you.',
  key: 'Enter the API key (app key).',
  secret: 'Enter the secret key.',
}

/** The engine's reason as the start of a sentence. */
const sentence = (text: string) => text.charAt(0).toUpperCase() + text.slice(1)

/** Where the key and secret are kept, in words (rule K2). */
export function keyStoreNote(kind: MarketDataStatus['key_store']['kind']): string {
  return kind === 'memory'
    ? 'Development setting: the key and secret are kept in memory only and forgotten when the app closes. They are never written to a file, the database, a log or a screen.'
    : 'The key and secret are kept in this computer’s key store (Windows Credential Manager or Linux Secret Service). They are never written to a file, the database, a log or a screen.'
}

export function SetUpForm({
  keyStore,
  server: initialServer = '',
  onSubmit,
  onCancel,
}: {
  keyStore: MarketDataStatus['key_store']
  server?: string
  onSubmit: (values: SetUpValues) => Promise<void>
  onCancel?: () => void
}) {
  const [server, setServer] = useState(initialServer)
  const [key, setKey] = useState('')
  const [secret, setSecret] = useState('')
  const [showSecret, setShowSecret] = useState(false)
  const [busy, setBusy] = useState(false)
  const [errors, setErrors] = useState<Partial<Record<FieldName, string>>>({})
  const [refused, setRefused] = useState<EngineError | Error | null>(null)
  const noKeyStore = keyStore.problem !== null

  const submit = async (e: FormEvent) => {
    e.preventDefault()
    if (busy) return
    const values = { provider: 'xts', server: server.trim(), key: key.trim(), secret }
    const missing: Partial<Record<FieldName, string>> = {}
    for (const name of ['server', 'key', 'secret'] as const) if (!values[name]) missing[name] = EMPTY[name]
    setErrors(missing)
    setRefused(null)
    if (Object.keys(missing).length) return
    setBusy(true)
    try {
      await onSubmit(values)
    } catch (error) {
      const field = error instanceof EngineError ? FIELD_OF[error.problem.code] : undefined
      if (field && error instanceof EngineError) setErrors({ [field]: error.problem.detail })
      else setRefused(error instanceof Error ? error : new Error(String(error)))
    } finally {
      setBusy(false)
    }
  }

  return (
    <form onSubmit={(e) => void submit(e)} noValidate className="flex flex-col gap-4 px-4">
      <FieldGroup className="gap-3.5">
        <Field>
          <FieldLabel htmlFor="md-provider">Provider</FieldLabel>
          <NativeSelect id="md-provider" value="xts" disabled={busy} onChange={() => undefined} className="w-56">
            <NativeSelectOption value="xts">XTS</NativeSelectOption>
          </NativeSelect>
          <FieldDescription>More providers can be added later.</FieldDescription>
        </Field>
        <Field data-invalid={!!errors.server}>
          <FieldLabel htmlFor="md-server">Server address</FieldLabel>
          <InputGroup>
            <InputGroupAddon>
              <ServerIcon />
            </InputGroupAddon>
            <InputGroupInput
              id="md-server"
              className="font-mono"
              placeholder="https://your-broker-server"
              autoComplete="off"
              spellCheck={false}
              value={server}
              disabled={busy}
              aria-invalid={!!errors.server}
              onChange={(e) => setServer(e.target.value)}
              onBlur={() => server.trim() && setErrors((x) => ({ ...x, server: undefined }))}
            />
          </InputGroup>
          {errors.server ? (
            <FieldError>{errors.server}</FieldError>
          ) : isPlainHttp(server) ? (
            <PlainHttpWarning travels={TRAVELS.marketData} />
          ) : (
            <FieldDescription>From your broker, with the Market Data API keys.</FieldDescription>
          )}
        </Field>
        <Field data-invalid={!!errors.key}>
          <FieldLabel htmlFor="md-key">API key</FieldLabel>
          <InputGroup>
            <InputGroupAddon>
              <KeyRoundIcon />
            </InputGroupAddon>
            <InputGroupInput
              id="md-key"
              className="font-mono"
              placeholder="App key"
              autoComplete="off"
              spellCheck={false}
              value={key}
              disabled={busy}
              aria-invalid={!!errors.key}
              onChange={(e) => setKey(e.target.value)}
              onBlur={() => key.trim() && setErrors((x) => ({ ...x, key: undefined }))}
            />
          </InputGroup>
          {errors.key && <FieldError>{errors.key}</FieldError>}
        </Field>
        <Field data-invalid={!!errors.secret}>
          <FieldLabel htmlFor="md-secret">Secret</FieldLabel>
          <InputGroup>
            <InputGroupAddon>
              <LockIcon />
            </InputGroupAddon>
            <InputGroupInput
              id="md-secret"
              type={showSecret ? 'text' : 'password'}
              placeholder="Secret key"
              autoComplete="off"
              spellCheck={false}
              value={secret}
              disabled={busy}
              aria-invalid={!!errors.secret}
              onChange={(e) => setSecret(e.target.value)}
              onBlur={() => secret && setErrors((x) => ({ ...x, secret: undefined }))}
            />
            <InputGroupAddon align="inline-end">
              <InputGroupButton size="icon-xs" aria-label={showSecret ? 'Hide the secret' : 'Show the secret'} aria-pressed={showSecret} onClick={() => setShowSecret((v) => !v)}>
                {showSecret ? <EyeIcon /> : <EyeOffIcon />}
              </InputGroupButton>
            </InputGroupAddon>
          </InputGroup>
          {errors.secret && <FieldError>{errors.secret}</FieldError>}
        </Field>
      </FieldGroup>
      {refused && (
        <DangerAlert role="alert">
          <CircleXIcon />
          <AlertDescription>
            {refused.message}
            {refused instanceof EngineError && (
              <span className="text-muted-foreground">
                {' '}
                Trace id <span className="font-mono">{refused.problem.trace_id}</span>
              </span>
            )}
          </AlertDescription>
        </DangerAlert>
      )}
      {noKeyStore && (
        <DangerAlert role="alert">
          <CircleXIcon />
          <AlertDescription>
            {sentence(keyStore.problem ?? '')}. Market Data stays off, because the key and secret are never written anywhere else.
          </AlertDescription>
        </DangerAlert>
      )}
      <div className="flex flex-wrap items-center gap-2.5">
        <Button type="submit" disabled={busy || noKeyStore}>
          {busy ? <Spinner data-icon="inline-start" /> : <PlugZapIcon data-icon="inline-start" />}
          {busy ? 'Logging in' : 'Test and connect'}
        </Button>
        {onCancel && (
          <Button type="button" variant="outline" disabled={busy} onClick={onCancel}>
            Cancel
          </Button>
        )}
        <span className="text-muted-foreground">Logs in first; keeps the key and secret only if the login works.</span>
      </div>
      <Alert>
        <ShieldCheckIcon />
        <AlertDescription>{keyStoreNote(keyStore.kind)}</AlertDescription>
      </Alert>
    </form>
  )
}
