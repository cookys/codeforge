// B104' display golden: an old summary.json sentinel goes through register.tsx readUsage
// ($.fs.stat / $.fs.read) into the usage pane and the panel side. The 5h window keeps its
// percent and grows no countdown (the unknown form). A real 7d reset beside it still counts down.
import { expect, test } from 'claude-code/testing'
import type { TestBody } from 'claude-code/testing'

import { parseUsage } from '../hooks/model'

const LIVE = '/run/user/1000/autopilot'
const SUMMARY = LIVE + '/codeforge/usage/summary.json'
const SENTINEL_S = 4102444800
// A real reset one hour out. A few milliseconds of test time lands on either label.
const HOUR = /(?:1h00m|59m)/

const PANE = {
  plugin: 'forge-stats',
  component: 'Pane',
  requestId: 'forge-stats',
  props: { title: 'Forge stats', isFocused: false, bodyColumns: 70, placement: 'dock', scroll: { offset: 0, bodyRows: 40 }, view: {} },
} as const

type Node = { type: string; props?: Record<string, unknown>; children?: (Node | string)[] }
const textOf = (n: Node | string): string => (typeof n === 'string' ? n : (n.children ?? []).map(textOf).join(''))
const rowsOf = (tree: unknown) => ((tree as Node).children ?? []).map(textOf)

type PLine = { text: string; tone?: string }[]
const tierText = (lines: PLine[]) => lines.map(l => l.map(x => x.text).join(''))

const summaryText = (now: number) => JSON.stringify({
  schema: 'codeforge.usage-summary/1',
  generated_at_ms: now,
  host: 'host-00000000',
  prices_as_of: '2026-11-06',
  accounts: [{ alias: 'work', written_at_ms: now, five_hour: { pct: 0.5, resets_at: SENTINEL_S }, seven_day: { pct: 0.5, resets_at: Math.floor(now / 1000) + 3600 } }],
  days: [],
})

const world = (on: Parameters<TestBody>[1], text: string) => {
  on('command.register', () => ({ value: { command: 'forge-stats' } }))
  on('ui.open', () => ({ value: { isPlaced: true } }))
  on('session.start', (_, e) => ({ cwd: e.cwd }))
  on('env.get', (_, e) => ({ value: e.name === 'HOME' ? '/home/t' : e.name === 'CODEFORGE_LOCALE' ? 'zh-TW' : undefined }))
  on('process.run', () => ({ value: { exitCode: 0, stdout: '1000\n', stderr: '' } }))
  on('fs.stat', (_, e) => {
    if (e.path === SUMMARY) return { value: { kind: 'file', size: text.length, mtimeMs: 0, isLink: false } }
    throw new Error('ENOENT ' + e.path)
  })
  on('fs.read', (_, e) => {
    if (e.path === '/home/t/.autopilot/live-pointer.json') return { value: JSON.stringify({ live_base: LIVE }) }
    if (e.path === SUMMARY) return { value: text }
    throw new Error('ENOENT ' + e.path)
  })
}

const READER = {
  name: 'autopilot',
  register: ((on: any) => {
    on('ui.render', { component: 'Pane', requestId: 'live' }, async ($: any, e: any) => {
      const { Text } = $.ui.resolve(e)
      const got = await $.state.get({ plugin: 'forge-stats', key: 'panel' })
      return <Text key="v">{JSON.stringify(got.value ?? null)}</Text>
    })
  }) as never,
}
const LIVE_PANE = { plugin: 'autopilot', component: 'Pane', requestId: 'live', surface: 'terminal', props: { title: 'live', isFocused: false, bodyColumns: 100, placement: 'dock', scroll: { offset: 0, bodyRows: 40 }, view: {} } } as const

test('display golden: an old summary.json sentinel renders unknown and no countdown', { plugins: [READER] }, async ($, on) => {
  const now = Date.now()
  const text = summaryText(now)
  world(on, text)
  await $.session.start({ cwd: '/', surface: 'terminal', isInteractive: true })

  const ui = await $.ui.mount({ ...PANE, surface: 'terminal' })
  await ui.press({ key: 'tab-usage' })
  const account = rowsOf(await ui.drawn()).find(r => r.includes('5h') && r.includes('7d'))
  // Unknown form on the pane: 5h keeps 50% and has no duration; 7d still counts down.
  expect(account).toMatch(new RegExp(`^  work {10}5h 50%  7d 50% ${HOUR.source}$`))
  await ui.unmount()

  const live = await $.ui.mount(LIVE_PANE)
  const raw = (await live.find({ type: 'Text' })) as { text: string } | undefined
  await live.unmount()
  const panel = JSON.parse(raw?.text ?? 'null') as { side: { usage: { tiers: Record<string, PLine[]> }; usage_full: { tiers: Record<string, PLine[]> } }; usage: { tiers: Record<string, PLine[]> } }
  const side50 = tierText(panel.side.usage.tiers['50'])
  const sideFull = tierText(panel.side.usage_full.tiers['40']).slice(0, 2)
  expect(side50[0]).toBe('5h ▰▰▰▰▰▱▱▱▱▱ 50%')
  expect(side50[0].includes('後重置')).toBe(false)
  expect(side50[1]).toMatch(new RegExp(`^7d ▰▰▰▰▰▱▱▱▱▱ 50% · ${HOUR.source} 後重置$`))
  expect(sideFull[0]).toBe('5h ▰▰▰▰▱▱▱▱ 50%')
  expect(sideFull[0].includes('後重置')).toBe(false)
  expect(sideFull[1]).toMatch(new RegExp(`^7d ▰▰▰▰▱▱▱▱ 50% · ${HOUR.source} 後重置$`))
  const wide = tierText(panel.usage.tiers['100']).find(l => l.includes('5h'))
  expect(wide).toMatch(new RegExp(`^  work {10}5h 50%  7d 50% ${HOUR.source}$`))
  // `7d` is the window label. A leaked sentinel countdown is a multi-digit day count (probe: `26695d`).
  expect(/\d{2,}d/.test(wide ?? '')).toBe(false)

  const parsed = parseUsage(text, now)
  expect(parsed.status).toBe('ok')
  expect(parsed.accounts[0]?.fiveHour).toEqual({ pct: 0.5, resetsAtMs: null })
  expect(parsed.accounts[0]?.sevenDay).toEqual({ pct: 0.5, resetsAtMs: (Math.floor(now / 1000) + 3600) * 1000 })
})
