// B103: a narrow pane (<=80) must keep the pet tab's stat line whole. The panel reader
// clips a tier line that is wider than the tier, and the pane's side-by-side sprite
// leaves the text column even narrower (register.tsx passes cols minus the sprite).
import { expect, test } from 'claude-code/testing'
import type { TestBody } from 'claude-code/testing'

import { displayWidth } from '../hooks/model'
import { FERRIS } from './ferris-sprite'

const LIVE = '/run/user/1000/autopilot'
const PET = LIVE + '/codeforge/pet.json'
const SPRITE_W = 24

type Node = { type: string; props?: Record<string, unknown>; children?: (Node | string)[] }
const textOf = (n: Node | string): string => (typeof n === 'string' ? n : (n.children ?? []).map(textOf).join(''))

const pet = (stats: { atk: number; hp: number; def: number; sup: number; ver: number }, extra: Record<string, unknown> = {}) => ({
  schema: 'codeforge.pet-view/1',
  written_at: new Date().toISOString(),
  pet: { name: 'Ferris', level: 3, xp: 25, xp_to_next: 100, mood: null, strategy: 'explorer', message: null, ...stats, ...extra },
  village: {
    id: 'rust',
    display_name: 'The Forge-Ruins',
    language: 'Rust',
    tagline: 'x',
    rgb: [215, 95, 0],
    art_small: [' _~^~^~_'],
    art_full: ['   _~^~^~_'],
    sprite: FERRIS,
  },
})

const SMALL = { atk: 19, hp: 16, def: 11, sup: 18, ver: 13 }
const FAT = 10_000_000

// text column beside a 24-wide sprite: bodyColumns - 2, then sprite width and the 2-cell gap
const textCols = (bodyColumns: number) => {
  const cols = Math.max(30, bodyColumns - 2)
  return cols >= SPRITE_W + 2 + 28 ? cols - SPRITE_W - 2 : cols
}

const base = (on: Parameters<TestBody>[1], snapshot: unknown, locale?: string) => {
  on('command.register', () => ({ value: { command: 'forge-stats' } }))
  on('ui.open', () => ({ value: { isPlaced: true } }))
  on('session.start', (_, e) => ({ cwd: e.cwd }))
  on('env.get', (_, e) => ({ value: e.name === 'HOME' ? '/home/t' : e.name === 'CODEFORGE_LOCALE' ? locale : undefined }))
  on('fs.read', (_, e) => {
    if (e.path === '/home/t/.autopilot/live-pointer.json') return { value: JSON.stringify({ live_base: LIVE }) }
    if (e.path === PET) return { value: JSON.stringify(snapshot) }
    throw new Error('ENOENT ' + e.path)
  })
}

const isBox = (n: Node) => n.type === 'Box'
function statColumn(n: Node | string): Node | null {
  if (typeof n === 'string') return null
  const kids = (n.children ?? []).filter((c): c is Node => typeof c !== 'string')
  if (isBox(n) && kids.length > 0 && kids.every(k => k.type === 'Box') && textOf(n).includes('ATK')) return n
  for (const k of kids) {
    const hit = statColumn(k)
    if (hit) return hit
  }
  return null
}

test('a narrow pane (60 and 80) beside the sprite keeps every stat token whole and inside the text column', async ($, on) => {
  base(on, pet(SMALL))
  await $.session.start({ cwd: '/', surface: 'terminal', isInteractive: true })
  for (const bodyColumns of [60, 80]) {
    const ui = await $.ui.mount({
      plugin: 'forge-stats',
      component: 'Pane',
      requestId: 'forge-stats',
      surface: 'terminal',
      props: { title: 'Forge stats', isFocused: false, bodyColumns, placement: 'dock', scroll: { offset: 0, bodyRows: 40 }, view: {} },
    })
    const tree = (await ui.drawn()) as Node
    const col = statColumn(tree)
    expect(col !== null).toBe(true)
    const rows = ((col?.children ?? []) as (Node | string)[]).map(textOf)
    const budget = textCols(bodyColumns)
    for (const r of rows) expect(displayWidth(r)).toBeLessThanOrEqual(budget)
    for (const token of ['ATK 19', 'HP 16', 'DEF 11', 'SUP 18', 'VER 13']) {
      expect(rows.some(r => r.includes(token))).toBe(true)
    }
    expect(rows.some(r => r.includes('…'))).toBe(false)
    await ui.unmount()
  }
})

const READER = {
  name: 'autopilot',
  register: ((on: any) => {
    on('ui.render', { component: 'Pane', requestId: 'live' }, async ($: any, e: any) => {
      const { Text } = $.ui.resolve(e)
      const got = await $.state.get({ plugin: 'forge-stats', key: 'panel' })
      return <Text key="v">{JSON.stringify(got.value?.pet?.tiers ?? null)}</Text>
    })
  }) as never,
}
const LIVE_PANE = { plugin: 'autopilot', component: 'Pane', requestId: 'live', surface: 'terminal', props: { title: 'live', isFocused: false, bodyColumns: 100, placement: 'dock', scroll: { offset: 0, bodyRows: 40 }, view: {} } } as const

test('narrow panel tiers (60 and 80) keep fat stat numbers whole on lines no wider than the tier', { plugins: [READER] }, async ($, on) => {
  base(on, pet({ atk: FAT, hp: FAT, def: FAT, sup: FAT, ver: FAT }), 'zh-TW')
  await $.session.start({ cwd: '/', surface: 'terminal', isInteractive: true })
  const ui = await $.ui.mount(LIVE_PANE)
  const raw = (await ui.find({ type: 'Text' })) as { text: string } | undefined
  await ui.unmount()
  const tiers = JSON.parse(raw?.text ?? 'null') as Record<string, { text: string }[][]>
  for (const w of [60, 80]) {
    const lines = (tiers[String(w)] ?? []).map(l => l.map(s => s.text).join(''))
    expect(lines.length > 0).toBe(true)
    for (const l of lines) expect(displayWidth(l)).toBeLessThanOrEqual(w)
    for (const token of ['屬性', `ATK ${FAT}`, `HP ${FAT}`, `DEF ${FAT}`, `SUP ${FAT}`, `VER ${FAT}`]) {
      expect(lines.some(l => l.includes(token))).toBe(true)
    }
    expect(lines.some(l => l.includes('…'))).toBe(false)
  }
})
