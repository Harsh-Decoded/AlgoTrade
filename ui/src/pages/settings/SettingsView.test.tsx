// Settings in the states of the approved preview (brief ALG-8c F1 to F5; docs/design/screens/settings): the page; Try an
// alert while the test alert is on its way, once it came, and when it did not come in time; before the engine runs.
// About this copy is the shared details (components/app/about.tsx), drawn from the app's state and not here. Drawn
// from plain values with React's own server renderer. Sample values only: no real client, account or path.
import { renderToStaticMarkup } from 'react-dom/server'
import { describe, expect, it } from 'vitest'
import type { About } from '@/lib/engine/types'
import { emaBandView, strategyView } from '@/test/rows'
import { SettingsScreen, type SettingsScreenProps } from './SettingsPage'
import { missingSignalWords, testAlertState, testNote, waitingWords } from './settingsWords'

const ENTITY: Record<string, string> = { lt: '<', gt: '>', amp: '&', quot: '"', '#x27': "'" }
const textOf = (html: string) =>
  html
    .replace(/<[^>]+>/g, ' ')
    .replace(/\s+/g, ' ')
    .replace(/&(lt|gt|amp|quot|#x27);/g, (_, name: string) => ENTITY[name]!)

const nothing = () => undefined
const TODAY = '2026-12-15'

const ABOUT: About = {
  version: '0.1.0',
  commit: '9b41d27',
  built_at: '2026-12-15T12:30:00Z',
  mode: 'paper',
  database: 'PostgreSQL 18 on 127.0.0.1:54329, database trading',
  alert_receiver: '127.0.0.1:8442',
  settings_file: '/home/demo/.local/share/app/settings.toml',
  log_folder: '/home/demo/.local/share/app/logs',
  log_file: 'app.2026-12-15.log',
  log_level: 'info',
}

function draw(over: Partial<SettingsScreenProps> = {}) {
  const html = renderToStaticMarkup(
    <SettingsScreen about={ABOUT} strategies={[strategyView(), emaBandView()]} today={TODAY} test={{ kind: 'idle' }} onTry={nothing} onOpen={nothing} onOpenFolder={nothing} {...over} />,
  )
  return { html, text: textOf(html) }
}

describe('Settings', () => {
  it('says when live trading is on, since when, and that the header’s switch turns it off (brief ALG-9 A1)', () => {
    const { text } = draw({ liveSwitch: { on: true, since: '2026-12-15T04:28:00Z' } })
    expect(text).toContain('and where the logs and records are. LIVE')
    expect(text).toContain('Trading mode Live trading is on since 09:58:00 LIVE Runs you made Live send real orders to the broker, each with its account’s algo ID')
  })

  it('the trading mode, how alerts reach you, the defaults new runs start from, and where the logs are (rules F1 to F4)', () => {
    const { text } = draw()
    expect(text).toContain('Settings How this copy works: the trading mode, what new runs start from, how alerts reach you, and where the logs and records are. PAPER')
    expect(text).toContain('Trading mode Paper only: live trading is off PAPER Every order is simulated in the paper ledger on live prices; none goes to the broker.')
    expect(text).toContain('The Live switch in the header, left of the bell, turns live trading on and off.')
    expect(text).toContain('Paper trading')
    expect(text).toContain('In the app: a pop-up, and the bell keeps them (Logs and alerts) Always')
    expect(text).toContain('On the desktop, while this window is not in front On · can be turned off for the app in this computer’s notification settings')
    expect(text).toContain('Other channels, such as Telegram or email Later')
    expect(text).toContain('Try an alert A test alert comes 5 seconds after you press it: time to put another window in front. It is kept, marked Test.')
    expect(text).toContain('At start Enter the strategy’s current side at once: On Overnight hedge On · 3% from spot · bought 15:15 · sold 09:16 Expiry day roll 13:30')
    expect(text).toContain(
      'Missing signals Each strategy’s own times, on Strategies (ADC TF: alert after 1 min 30 s, square off after 5 min; EMA Band: alert after 11 min, square off after 30 min)',
    )
    expect(text).toContain('Quantity, max loss Chosen for each run New strategy run Strategies')
    expect(text).toContain('Log folder /home/demo/.local/share/app/logs Copy Open folder')
    expect(text).toContain('One a day (IST), such as app.2026-12-15.log')
    expect(text).toContain('Level info , from the settings file, read at start-up')
    expect(text).toContain('Deleting Nothing is deleted until you decide how long records are kept (Q-3) Logs and alerts')
  })

  it('Try an alert: waiting for it, then it came, or it did not come in time (rule F3)', () => {
    const waiting = draw({ test: { kind: 'waiting', seconds: 4 } })
    expect(waiting.text).toContain('Test alert in 4 s')
    expect(waiting.html).toMatch(/<button[^>]*disabled=""[^>]*>.*Test alert in 4 s/)
    expect(draw({ test: { kind: 'came', at: '2026-12-15T05:59:09Z' } }).text).toContain(
      'Try an alert The test alert came at 11:29:09: here as a pop-up and in the bell. If it did not reach the desktop while another window was in front, allow notifications for',
    )
    expect(draw({ test: { kind: 'late' } }).text).toContain('Try an alert The test alert has not come: the App log in Logs and alerts says why. Try again.')
  })

  it('before the engine runs: the folder and level are not known yet', () => {
    const { text } = draw({ about: null })
    expect(text).toContain('Log folder —')
    expect(text).toContain('Level —')
  })
})

describe('Settings words', () => {
  it('the missing-signal times of the strategies in use, not the retired or development ones (rule F2)', () => {
    expect(missingSignalWords([strategyView(), strategyView({ name: 'Old', retired_at: '2026-12-15T04:00:00Z' }), strategyView({ name: 'Try', development: true })])).toBe(
      'Each strategy’s own times, on Strategies (ADC TF: alert after 1 min 30 s, square off after 5 min)',
    )
    expect(missingSignalWords(undefined)).toBe('Each strategy’s own times, on Strategies')
  })

  it('a test alert: idle, waiting with the seconds left, came, or late 10 s past its time (rule F3)', () => {
    const comesAt = '2026-12-15T06:01:08Z'
    const at = Date.parse(comesAt)
    expect(testAlertState(null, null, at)).toEqual({ kind: 'idle' })
    expect(testAlertState({ comesAt }, null, at - 4_200)).toEqual({ kind: 'waiting', seconds: 5 })
    expect(testAlertState({ comesAt }, null, at + 2_000)).toEqual({ kind: 'waiting', seconds: 1 })
    expect(testAlertState({ comesAt }, '2026-12-15T06:01:08.031Z', at + 500)).toEqual({ kind: 'came', at: '2026-12-15T06:01:08.031Z' })
    expect(testAlertState({ comesAt }, null, at + 10_001)).toEqual({ kind: 'late' })
    expect(waitingWords(3)).toBe('Test alert in 3 s')
    expect(testNote({ kind: 'idle' })).toBe('A test alert comes 5 seconds after you press it: time to put another window in front. It is kept, marked Test.')
  })
})
