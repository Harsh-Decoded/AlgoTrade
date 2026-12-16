// The Live log (brief ALG-8c D2; approved preview docs/design/screens/logs-and-alerts, "Live log"): the drawer over the
// page with the app log's newest lines as they are written, its level and search, "Open App log"; no lines yet; could
// not read. And how each look's lines join the ones shown: new first, none twice, a new day's file afresh. Drawn from
// plain values with React's own server renderer. Sample values only.
import { renderToStaticMarkup } from 'react-dom/server'
import { describe, expect, it } from 'vitest'
import { logLine } from '@/test/logs'
import { RUN_NAMES } from '@/test/records'
import { LiveLogDrawer, mergeLive, type LiveLogDrawerProps, type LiveRow } from './LiveLog'

const ENTITY: Record<string, string> = { lt: '<', gt: '>', amp: '&', quot: '"', '#x27': "'" }
const textOf = (html: string) =>
  html
    .replace(/<[^>]+>/g, ' ')
    .replace(/\s+/g, ' ')
    .replace(/&(lt|gt|amp|quot|#x27);/g, (_, name: string) => ENTITY[name]!)

const nothing = () => undefined
const NOW = Date.parse('2026-12-15T05:54:02Z')

const row = (offset: number, over: Partial<LiveRow['line']> = {}): LiveRow => ({
  key: `2026-12-15:${offset}`,
  line: logLine({ offset, ...over }),
  came: NOW - 700,
})

function draw(over: Partial<LiveLogDrawerProps> = {}) {
  const html = renderToStaticMarkup(
    <LiveLogDrawer
      rows={[row(1_904_220), row(1_903_900, { event: 'run.decided', message: 'Run decided on the message', run_id: RUN_NAMES[0]!.run_id, fields: [{ name: 'action', value: '"no_action"' }] })]}
      error={null}
      level="info_and_up"
      search=""
      runs={RUN_NAMES}
      besideList
      now={NOW}
      onLevel={nothing}
      onSearch={nothing}
      onAppLog={nothing}
      onChain={nothing}
      onClose={nothing}
      {...over}
    />,
  )
  return { html, text: textOf(html) }
}

describe('the Live log', () => {
  it('the newest lines as they are written, with the level, a search and the way to the App log (rule D2)', () => {
    const { text, html } = draw()
    expect(text).toContain('Live log updating every second the app log’s newest lines as they are written')
    expect(text).toContain('Warnings and errors Info and up Everything Open App log')
    expect(html).toContain('placeholder="Search the lines"')
    expect(html).toContain('aria-label="Close the Live log (Esc)"')
    expect(text).toContain('11:24:01.205 Info Decision recorded decision.recorded · D-5252 · action no_action · reason same_side')
    expect(text).toContain('11:24:01.205 Info Run decided on the message run.decided · D-5252 · NIFTY ADC TF #1 · action no_action')
  })

  it('no lines yet, nothing found yet, and could not read', () => {
    expect(draw({ rows: [] }).text).toContain('No lines yet: they show here as the app writes them.')
    expect(draw({ rows: [], search: 'D-5300' }).text).toContain('No new line with D-5300 yet.')
    expect(draw({ rows: [], error: new Error('the log folder is not readable') }).text).toContain('Could not read the app log')
  })

  it('a look’s lines go first, none twice; a new day’s file starts afresh; at most 300 kept', () => {
    const old = [row(300), row(200)]
    expect(mergeLive(old, [row(400), row(300)], false).map((r) => r.key)).toEqual(['2026-12-15:400', '2026-12-15:300', '2026-12-15:200'])
    expect(mergeLive(old, [{ ...row(10), key: '2026-12-16:10' }], true).map((r) => r.key)).toEqual(['2026-12-16:10'])
    const many = Array.from({ length: 320 }, (_, i) => row(10_000 - i))
    expect(mergeLive(old, many, false)).toHaveLength(300)
  })
})
