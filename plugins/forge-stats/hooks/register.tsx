import { GLYPHS } from '../vendor/tux/glyphs'
import { PALETTE } from '../vendor/tux/palette'
import { pct as tuxPct, pctInt } from '../vendor/tux/format'
import { atom, read, update } from 'claude-code'
import type { EngineInterface, Register } from 'claude-code'

import type { PetIcon, PetView, SessionView } from '../types'
import {
  GLYPH,
  KEY_W,
  displayWidth,
  halfBlockCells,
  heartbeatPath,
  BAND_SEEN_MS,
  heartbeatText,
  liveBaseOf,
  meter,
  padLeft,
  padRight,
  parseSessionView,
  parseSnapshot,
  sessionViewPath,
  staleMinutes,
  summaryParts,
  USAGE_STALE_MS,
  compactCount,
  countdown,
} from './model'
import type { UsageView } from './model'
import { NO_QUOTA, parseQuotaNs, pickProviders, pickViews, quotaBand, quotaBandForms, quotaEntries, quotaLiveCandidates, quotaLiveDir, quotaPaneLines, readUsageSummary, QUOTA_NS_MAX_BYTES } from './quota-view'
import type { DirEntry, QuotaState } from './quota-view'
import { byteLength, parseQuotaView, QUOTA_CONTRACT } from './quota'
import { CONTROL_ROWS, clipCells, newPaneScroll, scrolled, windowOf } from './pane-view'
import type { PaneScroll } from './pane-view'
import { PANEL_REFRESH_MS, panelState, panelTiers } from './panel'
import { sideState } from './side'
import { petIcon } from './pet-icon'
import { FLEET_MAX_BYTES, fleetLines, fleetQuotaPath, parseFleetQuota } from './fleet-view'
import type { FleetQuotaView } from './fleet-view'
import { localeFrom, makeT } from './strings'
import type { Locale, T } from './strings'

const PANE = 'forge-stats'

const pet = atom(
  { plugin: 'forge-stats', key: 'pet' } as const,
  { status: 'missing', readAt: 0, writtenAt: null, path: null, pet: null, village: null } as PetView,
  { shape: 'pet-3' },
)
const session = atom({ plugin: 'forge-stats', key: 'session' } as const, null as SessionView | null, { shape: 'session-1' })

// Is autopilot loaded in this session? Its live mod declares the `autopilot.fleet` atom, so a read that returns any value means it is there (01M7MBV76H).
async function autopilotLoaded($: EngineInterface) {
  try {
    const got = await ($.state.get as (ref: { plugin: string; key: string }) => Promise<{ value: unknown }>)({ plugin: 'autopilot', key: 'fleet' })
    return got.value !== undefined && got.value !== null
  } catch (_e) {
    return false
  }
}

// Module variables: recomputed on every session.start (a reload runs it again).
let locale: Locale = 'en'
// Sprite animation: the frame on screen and the cells last sent, so an unchanged frame is never
// re-sent. Kept out of $.state on purpose: a state write would redraw the whole pane every frame.
let spriteFrame = 0
let lastCells: string | null = null
const SPRITE_KEY = 'pet-sprite'
// Band and heartbeat (statusline-band plan §2.5). The band is the only layout (shared-TUI plan P1b): a stored `layout: pane` is
// migrated to `band` at session.start, and the pane opens only on an explicit `/forge-stats` (it is never a standing layout).
let sid = ''
// The live base codeforge wrote pet.json into: heartbeats go there, so the statusline finds them.
let liveBase: string | null = null
// the pet view refreshPet last read (the panel writer runs outside a render, where the atom is not read)
// the session lights refreshSession last read (the panel writer runs outside a render, where the atom is not read)
let sessionNow: SessionView | null = null
let petNow: PetView = { status: 'missing', readAt: 0, writtenAt: null, path: null, pet: null, village: null }
// B34: the band drew itself (the summary row or the columns) since the last heartbeat; the heartbeat turns it into bandSeenAt on its own clock (a render
// reads no clock). bandSeenAt is null before the first draw.
let bandDrew = false
let bandSeenAt: number | null = null
const t = (): T => makeT(locale)

// The pet tab's icon (pet-icon.ts), decided once per session from the env: literal names, one call each (a variable name breaks the module load).
let iconNow: PetIcon = petIcon({ term: undefined, lcAll: undefined, lcCtype: undefined, lang: undefined, pick: undefined })
async function resolveIcon($: EngineInterface): Promise<PetIcon> {
  const term = await $.env.get('TERM').catch(() => undefined)
  const lcAll = await $.env.get('LC_ALL').catch(() => undefined)
  const lcCtype = await $.env.get('LC_CTYPE').catch(() => undefined)
  const lang = await $.env.get('LANG').catch(() => undefined)
  const pick = await $.env.get('CODEFORGE_PET_ICON').catch(() => undefined)
  return petIcon({ term: term || undefined, lcAll: lcAll || undefined, lcCtype: lcCtype || undefined, lang: lang || undefined, pick: pick || undefined })
}

async function resolveLocale($: EngineInterface): Promise<Locale> {
  const env = await $.env.get('CODEFORGE_LOCALE').catch(() => undefined)
  let language: string | null = null
  try {
    const home = await $.env.get('HOME')
    const text = home ? await $.fs.read(home + '/.claude/settings.json') : null
    const parsed = typeof text === 'string' ? (JSON.parse(text) as { language?: unknown }) : null
    if (parsed && typeof parsed.language === 'string') language = parsed.language
  } catch {
    language = null
  }
  const lang = (await $.env.get('LC_ALL').catch(() => undefined)) || (await $.env.get('LANG').catch(() => undefined))
  return localeFrom({ env, language, lang })
}

// Snapshot bases; summary mode uses B100's full scan, with the existing pointer after override.
// Pet, heartbeat and sibling readers retain their existing candidates.
async function liveBases($: EngineInterface, purpose: 'snapshot' | 'summary' = 'snapshot'): Promise<string[]> {
  const home = (await $.env.get('HOME').catch(() => undefined)) || undefined
  const over = (await $.env.get('AUTOPILOT_LIVE_DIR').catch(() => undefined)) || undefined
  const xdg = (await $.env.get('XDG_RUNTIME_DIR').catch(() => undefined)) || undefined
  let pointed: string | undefined
  if (home) {
    try {
      const text = await $.fs.read(home + '/.autopilot/live-pointer.json')
      const ptr = typeof text === 'string' ? (JSON.parse(text) as { live_base?: unknown }) : null
      if (ptr && typeof ptr.live_base === 'string' && ptr.live_base !== '') pointed = ptr.live_base
    } catch {
      pointed = undefined
    }
  }
  if (purpose === 'summary') {
    const candidates = quotaLiveCandidates({ AUTOPILOT_LIVE_DIR: over, XDG_RUNTIME_DIR: xdg, HOME: home }, await quotaUid($), 'summary').map(c => c.dir)
    if (pointed) candidates.splice(over ? 1 : 0, 0, pointed)
    return [...new Set(candidates.map(p => p.length > 1 ? p.replace(/\/+$/, '') : p))]
  }
  const bases = [over, pointed, xdg ? xdg + '/autopilot' : undefined, home ? home + '/.autopilot' : undefined]
  return [...new Set(bases.filter((x): x is string => typeof x === 'string'))]
}

// Next idle frame → $.ui.blit, only when the cells change. A deny (pane closed, Raster not
// mounted, non-terminal surface) is fine: the next render draws the current frame anyway.
async function stepSprite($: EngineInterface) {
  const view = await read($, pet)
  const sprite = view.status === 'ok' ? (view.village?.sprite ?? null) : null
  if (sprite === null) return
  spriteFrame = (spriteFrame + 1) % sprite.frames.length
  const { cells } = halfBlockCells(sprite, spriteFrame)
  if (paneTab === 'pet' && cells !== lastCells) {
    lastCells = cells
    // literal routing at the call site (pixel-pet plan §2.5); must match PANE and SPRITE_KEY
    await $.ui.blit({ requestId: 'forge-stats', key: 'pet-sprite', cells })
  }
}

// The heartbeat: is forge-stats alive in this session, and in which layout? Autopilot reads `layout`/`summary_row`; the codeforge statusline no longer reads it.
// It never asks for a render: an invalidate every 2 s redrew the whole UI for a `band_seen` nobody reads.
async function writeHeartbeat($: EngineInterface) {
  if (liveBase === null || sid === '') return
  try {
    const now = await $.clock.now()
    if (bandDrew) {
      bandSeenAt = now
      bandDrew = false
    }
    const age = bandSeenAt === null ? Infinity : now - bandSeenAt
    await $.fs.write(heartbeatPath(liveBase, sid), heartbeatText(sid, now, 'band', age < BAND_SEEN_MS))
  } catch {
    // best effort: a missed beat is retried at the next tick
  }
}

async function refreshPet($: EngineInterface) {
  const bases = await liveBases($)
  const candidates = bases.map(b => b + '/codeforge/pet.json')
  let text: string | null = null
  let path: string | null = candidates[0] ?? null
  for (const c of candidates) {
    try {
      const v = await $.fs.read(c)
      if (typeof v === 'string') {
        text = v
        path = c
        break
      }
    } catch {
      // not there: next candidate
    }
  }
  const next = parseSnapshot(text, path, Date.now())
  petNow = next
  await update($, pet, () => next)
  liveBase = liveBaseOf(text === null ? null : path) ?? bases[0] ?? null
  if (liveBase === null || sid === '') return
  let viewText: string | null = null
  try {
    const v = await $.fs.read(sessionViewPath(liveBase, sid))
    viewText = typeof v === 'string' ? v : null
  } catch {
    viewText = null
  }
  const view = parseSessionView(viewText, sid)
  sessionNow = view
  await update($, session, () => view)
}

// ---------------------------------------------------------------------------------------------
// lines: a line is a list of segments; a segment's role is the only way colour enters the pane

type Role = 'structure' | 'idle' | 'dim' | 'bold' | 'mono'
type Seg = { text: string; role?: Role; color?: string }
type Line = Seg[]

const seg = (text: string, role?: Role, color?: string): Seg => ({ text, ...(role ? { role } : {}), ...(color ? { color } : {}) })

function rule(title: string, cols: number, note?: string): Line {
  const head = `${GLYPH.open} ${title}`
  const tail = note ? `  ${note} ` : ' '
  const fill = Math.max(2, cols - displayWidth(head) - displayWidth(tail))
  return [seg(GLYPH.open + ' ', 'structure'), seg(title, 'bold'), seg(tail, 'dim'), seg(GLYPH.rule.repeat(fill), 'structure')]
}

const cells = (ss: readonly Seg[]) => ss.reduce((n, s) => n + displayWidth(s.text), 0)

type Chunk = { segs: Seg[]; atomic?: boolean; dropLead?: boolean }

// The pane cuts a row at `cols` (wrap truncate) and the panel reader cuts a tier line at the tier width.
// A stat token that straddles that cut is misread, so each token stays whole and every line fits.
function pushFit(out: Line[], cols: number, head: Seg, chunks: Chunk[]): void {
  const budget = Math.max(cells([head]), cols)
  const hang = seg(' '.repeat(Math.min(KEY_W, Math.max(0, budget - 1))))
  let cur: Seg[] = [head]
  let used = cells(cur)
  const meaningful = (l: readonly Seg[]) => l.some(s => s.text.trim() !== '')
  const flush = () => {
    if (meaningful(cur)) out.push(cur)
    cur = [hang]
    used = cells(cur)
  }
  const trimLead = (segs: Seg[], dropLead: boolean) => (dropLead && cur.length <= 1 && segs[0]?.text === ' · ' ? segs.slice(1) : segs)
  const placeAtomic = (segs: Seg[], dropLead: boolean) => {
    let piece = trimLead(segs, dropLead)
    let w = cells(piece)
    if (cur.length > 1 && used + w > budget) {
      flush()
      piece = trimLead(segs, dropLead)
      w = cells(piece)
    }
    cur.push(...piece)
    used += w
  }
  const placeText = (s: Seg) => {
    let rest: Seg | null = s
    while (rest !== null && rest.text !== '') {
      const w = displayWidth(rest.text)
      if (used + w <= budget) {
        cur.push(rest)
        used += w
        break
      }
      if (cur.length > 1) {
        flush()
        continue
      }
      const room = budget - used
      const chars = Array.from(rest.text)
      let take = 0
      let tw = 0
      for (const ch of chars) {
        const cw = displayWidth(ch)
        if (take > 0 && tw + cw > room) break
        if (take === 0 && cw > room) {
          take = 1
          tw = cw
          break
        }
        tw += cw
        take++
      }
      cur.push({ ...rest, text: chars.slice(0, take).join('') })
      used += tw
      const left = chars.slice(take).join('')
      rest = left === '' ? null : { ...rest, text: left }
      if (rest !== null && used >= budget) flush()
    }
  }
  for (const chunk of chunks) {
    if (chunk.atomic) placeAtomic(chunk.segs, chunk.dropLead === true)
    else for (const s of chunk.segs) placeText(s)
  }
  if (meaningful(cur)) out.push(cur)
}

function petLines(view: PetView, cols: number, tr: T, now: number, withArt = true): Line[] {
  const { pet: p, village: v } = view
  if (view.status !== 'ok' || p === null || v === null) {
    const why = view.status === 'no-pet' ? tr('noPetAdopt') : view.status === 'bad' ? tr('badSnapshot') : tr('noSnapshot')
    return [[seg(`${GLYPH.empty} ${tr('noPet')}`, 'dim')], [seg('  ' + why, 'dim')]]
  }
  const out: Line[] = withArt ? v.art_full.map(a => [seg('  ' + a, 'mono')] as Line) : []
  if (withArt && v.art_full.length) out.push([seg(' ')])
  const label = (id: Parameters<T>[0]) => seg(padRight(tr(id), KEY_W), 'dim')
  pushFit(out, cols, label('name'), [{ segs: [seg(p.name, 'bold')] }, { segs: [seg(`  Lv.${p.level}`)], atomic: true }])
  pushFit(out, cols, label('village'), [{ segs: [seg(v.display_name)] }, { segs: [seg(` · ${v.language}`, 'dim')], atomic: true }])
  if (p.xp_to_next > 0) {
    const pct = padLeft(`${pctInt(p.xp / p.xp_to_next)}%`, 5)
    const frac = `  ${p.xp}/${p.xp_to_next}`
    let width = cols >= 100 ? 40 : Math.max(8, Math.min(20, cols - KEY_W - 18))
    while (width > 0 && KEY_W + width + displayWidth(pct) + displayWidth(frac) > cols) width--
    const ratio = p.xp / p.xp_to_next
    const m = meter(ratio, width)
    pushFit(out, cols, label('xp'), [
      ...(width > 0 ? [{ segs: [seg(m.on), seg(m.off, 'idle')], atomic: true }] : []),
      { segs: [seg(pct)], atomic: true },
      { segs: [seg(frac, 'dim')], atomic: true },
    ])
  }
  const stats: [string, number][] = [['ATK', p.atk], ['HP', p.hp], ['DEF', p.def], ['SUP', p.sup], ['VER', p.ver]]
  pushFit(
    out,
    cols,
    label('stats'),
    stats.map(([k, n], i) => ({
      segs: [...(i > 0 ? [seg(' · ', 'structure')] : []), seg(k + ' ', 'dim'), seg(String(n))],
      atomic: true,
      dropLead: i > 0,
    })),
  )
  if (p.strategy) pushFit(out, cols, label('strategy'), [{ segs: [seg(p.strategy)] }])
  if (p.message) pushFit(out, cols, label('says'), [{ segs: [seg(p.message)] }])
  const stale = staleMinutes(view, now)
  if (stale !== null) {
    const note = seg('  ' + tr('staleNote', { n: stale }), 'dim')
    if (displayWidth(note.text) <= cols) out.push([note])
    else pushFit(out, cols, seg(''), [{ segs: [note] }])
  }
  return out
}

// ---- the 用量 / usage tab (PM G36 phase 4): accounts, then today's models, read from codeforge's summary.json ----
type PaneTab = 'pet' | 'usage' | 'fleet'
let paneTab: PaneTab = 'pet'
// the chat-style window (guideline §13), per tab: stuck to the newest row or standing at a row; the content rows the last draw had (what ui.scroll clamps against)
const paneScroll: Record<PaneTab, PaneScroll> = { pet: newPaneScroll(), usage: newPaneScroll(), fleet: newPaneScroll() }
const paneTotal: Record<PaneTab, number> = { pet: 0, usage: 0, fleet: 0 }

// B100: first existing summary in the fixed candidate order, independent of pet's liveBase.
// Scan every candidate for divergence, then apply the existing bounded read to the chosen file.
async function readUsage($: EngineInterface, now: number): Promise<UsageView> {
  const bases = await liveBases($, 'summary')
  return readUsageSummary({ stat: path => $.fs.stat(path), read: path => $.fs.read(path) }, bases, now, async line => {
    const home = await $.env.get('HOME').catch(() => undefined)
    const debugBase = home ? home.replace(/\/+$/, '') + '/.autopilot' : bases[0]
    await $.fs.write(debugBase + '/forge-stats-debug.log', line + '\n')
  })
}

// ---- the 全部帳號 tab: `<base>/codeforge/usage/fleet-quota.json`, written by `codeforge usage collect` when CODEFORGE_FLEET_USAGE_DIR is set ----
// The tab exists only while that file does. `fleetPresent` is found by a stat outside any render (session start, command, the 15 s timer while drawn); the file itself
// is read in the render of that tab only, bounded the way the usage summary is. Never spawns codeforge.
let fleetPresent = false
async function fleetBases($: EngineInterface): Promise<string[]> {
  return [...new Set([...(liveBase !== null ? [liveBase] : []), ...(await liveBases($))])]
}
async function refreshFleetPresent($: EngineInterface) {
  let found = false
  for (const b of await fleetBases($)) {
    if ((await $.fs.stat(fleetQuotaPath(b)).catch(() => undefined)) !== undefined) {
      found = true
      break
    }
  }
  if (found !== fleetPresent) {
    fleetPresent = found
    void $.ui.invalidate('ui.render')
  }
}
async function readFleetQuota($: EngineInterface): Promise<FleetQuotaView> {
  for (const b of await fleetBases($)) {
    const path = fleetQuotaPath(b)
    const st = await $.fs.stat(path).catch(() => undefined)
    if (st === undefined) continue
    if (st.isLink || st.kind !== 'file' || st.size > FLEET_MAX_BYTES) return parseFleetQuota('{')
    try {
      const text = await $.fs.read(path)
      return parseFleetQuota(typeof text === 'string' ? text : '{')
    } catch {
      return parseFleetQuota('{')
    }
  }
  return parseFleetQuota(null)
}

// ---- the quota mirror (G40): autopilot's `<live_dir>/quota/<provider>/<alias>.json` views, read here, never written, never in a render ----
let quotaState: QuotaState = NO_QUOTA
// the last time anything was drawn (band or pane): the timer reads only while someone is looking (guideline §8-2)
let drawnAt = 0
let uidCache: number | null | undefined
const QUOTA_VIEW_CAP = 256
const QUOTA_WATCH_MS = 60_000

async function quotaUid($: EngineInterface): Promise<number | null> {
  if (uidCache !== undefined) return uidCache
  try {
    const r = await $.process.run(['id', '-u'])
    const n = Number(r.stdout.trim())
    uidCache = r.exitCode === 0 && Number.isInteger(n) && n >= 0 ? n : null
  } catch {
    uidCache = null
  }
  return uidCache
}

const dirEntries = async ($: EngineInterface, path: string): Promise<DirEntry[] | null> => {
  try {
    return (await $.fs.list(path)) as DirEntry[]
  } catch {
    return null
  }
}

/** Where the mirror root is (contract §21.3), with the candidates that exist found by `$.fs.stat`. */
async function quotaRoot($: EngineInterface): Promise<string | null> {
  const env = {
    AUTOPILOT_LIVE_DIR: (await $.env.get('AUTOPILOT_LIVE_DIR').catch(() => undefined)) || undefined,
    XDG_RUNTIME_DIR: (await $.env.get('XDG_RUNTIME_DIR').catch(() => undefined)) || undefined,
    HOME: (await $.env.get('HOME').catch(() => undefined)) || undefined,
  }
  const uid = env.AUTOPILOT_LIVE_DIR ? null : await quotaUid($)
  const there = new Set<string>()
  for (const c of quotaLiveCandidates(env, uid)) {
    const st = await $.fs.stat(c.dir).catch(() => undefined)
    if (st !== undefined && st.kind === 'dir' && !st.isLink) there.add(c.dir)
  }
  return quotaLiveDir(env, uid, d => there.has(d))
}

/**
 * Read one mirror file the safest way the mod API allows. `$.fs.read` has no no-follow flag and no size bound (see `FsReadCall`), so a fully race-free
 * open is impossible. What is done instead: the text is rejected when its UTF-8 length is over `cap` (before anything parses it), and the path is
 * `$.fs.stat`ed again after the read and must still be a regular file, not a link, of the size the listing reported.
 * RESIDUAL RACE: a swap to a link (or a growth) between the stat and the read, undone again before the second stat, is not seen, and a very large file is
 * still read whole before the cap rejects it. Accepted: there is no O_NOFOLLOW in the mod API, and the mirror directory is 0700 (same user only).
 * Returns null when the file is unreadable or rejected; `rejected` is true for a reject (counted as unreadable), false for a plain read failure.
 */
async function readChecked($: EngineInterface, path: string, listedSize: number, cap: number): Promise<{ text: string | null; rejected: boolean }> {
  let text: string
  try {
    const t = await $.fs.read(path)
    if (typeof t !== 'string') return { text: null, rejected: false }
    text = t
  } catch {
    return { text: null, rejected: false }
  }
  if (byteLength(text) > cap) return { text: null, rejected: true }
  const st = await $.fs.stat(path).catch(() => undefined)
  if (st === undefined || st.kind !== 'file' || st.isLink || st.size !== listedSize) return { text: null, rejected: true }
  return { text, rejected: false }
}

// Bounded: at most 64 provider dirs and 256 views, a view a regular file that is not a link and at most the contract's view cap (checked on the listing and again on the text).
async function refreshQuota($: EngineInterface, force = false) {
  try {
    if (!force && Date.now() - Math.max(drawnAt, await panelOpenAt($)) > QUOTA_WATCH_MS) return
    const root = await quotaRoot($)
    const dir = root === null ? undefined : await $.fs.stat(root + '/quota').catch(() => undefined)
    if (root === null || dir === undefined || dir.kind !== 'dir' || dir.isLink) {
      quotaState = NO_QUOTA
      return
    }
    const top = (await dirEntries($, root + '/quota')) ?? []
    let ns: string | null = null
    let bad = 0
    const nsEntry = top.find(e => e.name === 'namespace.json')
    if (nsEntry !== undefined && nsEntry.kind === 'file' && !nsEntry.isLink && nsEntry.size <= QUOTA_NS_MAX_BYTES) {
      const r = await readChecked($, root + '/quota/namespace.json', nsEntry.size, QUOTA_NS_MAX_BYTES)
      if (r.rejected) bad++
      ns = parseQuotaNs(r.text)
    }
    const { names, skipped: skippedDirs } = pickProviders(top)
    const raw: QuotaState['raw'] = []
    let skipped = skippedDirs
    let reads = 0
    for (const provider of names) {
      // the listing said a directory; it is looked at again right before it is listed (a swap to a link is a reject)
      const pst = await $.fs.stat(`${root}/quota/${provider}`).catch(() => undefined)
      if (pst === undefined) continue
      if (pst.kind !== 'dir' || pst.isLink) {
        bad++
        continue
      }
      const listed = await dirEntries($, `${root}/quota/${provider}`)
      if (listed === null) continue
      const picked = pickViews(provider, listed)
      bad += picked.bad
      for (const v of picked.views) {
        if (reads >= QUOTA_VIEW_CAP) {
          skipped++
          continue
        }
        reads++
        const got = await readChecked($, `${root}/quota/${provider}/${v.name}`, v.size, QUOTA_CONTRACT.view_max_bytes)
        const text = got.text
        const parsed = text === null ? null : parseQuotaView(text, provider, v.alias)
        if (parsed === null || parsed.status === 'bad') {
          bad++
          continue
        }
        bad += parsed.rejected
        raw.push({ provider, alias: v.alias, view: parsed })
      }
    }
    quotaState = { present: true, ns, raw, bad, skipped }
  } catch {
    // a read that fails keeps what was last read
  }
}

// When autopilot's integrated panel was last open (its `autopilot.panel_open_at_ms`, design v2 6(f)); 0 without autopilot, before it writes one, or for a value from the
// future (another plugin's data: a skewed or garbage stamp must not keep the mirror scanning). Read like the fleet summary.
async function panelOpenAt($: EngineInterface): Promise<number> {
  try {
    const got = await ($.state.get as (ref: { plugin: string; key: string }) => Promise<{ value: unknown }>)({ plugin: 'autopilot', key: 'panel_open_at_ms' })
    return typeof got.value === 'number' && Number.isFinite(got.value) && got.value <= Date.now() ? got.value : 0
  } catch (_e) {
    return 0
  }
}

// The integrated panel's 用量 / 寵物 content (codeforge.panel/1): the pane's own lines per tier width. Written when it changes and at least every PANEL_REFRESH_MS; a write
// redraws every site that read it while drawing. Never from a render (the host refuses it there).
let panelLast = ''
let panelAt = 0
async function writePanel($: EngineInterface) {
  const now = Date.now()
  const tr = t()
  const usage = await readUsage($, now)
  const quota = quotaState.present ? { state: quotaState, nowMs: now } : null
  const body = {
    usage: panelTiers(cols => usageLines(usage, cols, tr, now, quota)),
    pet: { title: tr('tabPet'), sprite: petNow.village?.sprite ?? null, tiers: panelTiers(cols => petLines(petNow, cols, tr, now, false)), icon: iconNow },
    side: sideState(usage, quota === null ? null : quotaEntries(quotaState, Math.floor(now / 1000)), sessionNow, now, tr),
  }
  const text = JSON.stringify(body)
  if (text === panelLast && now - panelAt < PANEL_REFRESH_MS) return
  await $.state.set({ plugin: 'forge-stats', key: 'panel' }, panelState(now, body.usage, body.pet, body.side))
  panelLast = text
  panelAt = now
}

const money = (c: number) => '$' + c.toFixed(2)
const lineWidth = (l: Line) => l.reduce((n, x) => n + displayWidth(x.text), 0)

// `quota` is the mirror when its directory exists (design §7 rule 7): then its blocks replace the G36 accounts rows and the models section stays. Without it, today's pane exactly.
function usageLines(view: UsageView, cols: number, tr: T, now: number, quota: { state: QuotaState; nowMs: number } | null = null): Line[] {
  const useQuota = quota !== null && quota.state.present
  const missing = (): Line => [seg('  ' + (view.status === 'bad' ? tr('usageBad') : tr('usageMissing')), 'dim')]
  if (view.status !== 'ok' && !useQuota) return [missing()]
  const out: Line[] = []
  if (useQuota) {
    out.push([seg(tr('usageAccounts'), 'dim')], ...quotaPaneLines(quota.state, quotaEntries(quota.state, Math.floor(quota.nowMs / 1000)), cols, quota.nowMs, tr))
    if (view.status !== 'ok') return [...out, missing()]
  }
  const age = view.generatedAt === null ? 0 : now - view.generatedAt
  if (age > USAGE_STALE_MS) out.push([seg('  ' + tr('usageAge', { n: Math.floor(age / 60_000) }) + ' · ' + tr('usageRefresh'), 'dim')])
  if (!useQuota) out.push([seg(tr('usageAccounts'), 'dim')])
  if (!useQuota && view.accounts.length === 0) out.push([seg('  ' + tr('usageNoAccounts'), 'dim')])
  for (const a of useQuota ? [] : view.accounts) {
    const win = (label: string, w: UsageView['accounts'][number]['fiveHour'], withReset: boolean): Seg[] =>
      w === null
        ? [seg(`  ${label} `, 'dim'), seg(GLYPH.empty, 'dim')]
        : [seg(`  ${label} `, 'dim'), seg(tuxPct(w.pct)), ...(withReset && w.resetsAtMs !== null ? [seg(' ' + countdown(w.resetsAtMs, now), 'dim')] : [])]
    const name = seg('  ' + padRight(a.name, KEY_W))
    // the widest form that fits: both windows with countdowns, then without, then 5h alone; a field is dropped whole, never cut
    const forms: Line[] = [
      [name, ...win('5h', a.fiveHour, true), ...win('7d', a.sevenDay, true)],
      [name, ...win('5h', a.fiveHour, false), ...win('7d', a.sevenDay, false)],
      [name, ...win('5h', a.fiveHour, false)],
      [name],
    ]
    out.push(forms.find(f => lineWidth(f) <= cols) ?? [name])
  }
  out.push([seg(tr('usageToday', { day: view.day }), 'dim')])
  if (view.models.length === 0) out.push([seg('  ' + tr('usageNone'), 'dim')])
  // model | tokens | requests | cost; the name takes what the numbers leave. Narrow (< 50) drops the requests column so a model id stays readable.
  const withReq = cols >= 50
  const nameW = Math.max(8, cols - 2 - 8 - (withReq ? 7 : 0) - 10)
  let total = 0
  let priced = false
  let unpriced = 0
  for (const m of view.models) {
    const name = displayWidth(m.model) > nameW ? [...m.model].slice(0, nameW - 1).join('') + '…' : m.model
    const cost = m.cost === null ? GLYPH.empty : (m.unpriced > 0 ? '≥' : '') + money(m.cost)
    const req = withReq ? [seg(padLeft(`${m.requests}${tr('usageReq')}`, 7), 'dim')] : []
    out.push([seg('  ' + padRight(name, nameW)), seg(padLeft(compactCount(m.tokens), 8)), ...req, seg(padLeft(cost, 10))])
    if (m.cost !== null) {
      total += m.cost
      priced = true
    }
    unpriced += m.unpriced
  }
  if (view.models.length > 0) {
    const sum = priced ? (unpriced > 0 ? '≥' : '') + money(total) : GLYPH.empty
    const head = '  ' + tr('usageTotal', { cost: sum })
    const note = unpriced > 0 ? tr('usageUnpriced', { n: unpriced }) : null
    // the unpriced note on the same line when it fits, else on its own: neither is ever cut
    if (note !== null && displayWidth(head + ' · ' + note) <= cols) out.push([seg(head, 'dim'), seg(' · ' + note, 'dim')])
    else {
      out.push([seg(head, 'dim')])
      if (note !== null) out.push([seg('  ' + note, 'dim')])
    }
  }
  return out
}

// The dim tail of the prompt hint line (PM, after the prompt-slot probe): this session's memory and brain lights in one short string, the memory first. A hidden light
// is left out; with both hidden there is no tail. The engine cuts it where the row ends and leaves it out under four columns.
export function promptTail(lights: SessionView | null, tr: T): string | undefined {
  if (lights === null) return undefined
  const parts: string[] = []
  if (lights.memory !== 'hidden') parts.push(`${tr('memory')} ${lights.active} ${tr('entries')}`)
  const brain: Record<Exclude<SessionView['brain'], 'hidden'>, string> = { ok: tr('brainOk'), degraded: tr('brainDegraded'), offline: tr('brainOffline'), pending: tr('brainPending') }
  if (lights.brain !== 'hidden') parts.push(`${tr('brain')} ${brain[lights.brain]}`)
  return parts.length === 0 ? undefined : parts.join(' · ')
}

// ---------------------------------------------------------------------------------------------

export const register: Register = on => {
  on('session.start', async ($, e, next) => {
    locale = await resolveLocale($)
    iconNow = await resolveIcon($)
    // a new session starts its animation from frame 0 with nothing sent yet
    spriteFrame = 0
    lastCells = null
    sid = await $.session.id().catch(() => '')
    // P1b: the pane layout is retired; a session that stored it gets the band, and the pane is not opened
    if ((await $.store.get('layout').catch(() => undefined)) === 'pane') await $.store.set('layout', 'band').catch(() => undefined)
    await $.command.register({ name: 'forge-stats', description: t()('cmdDesc') })
    await refreshPet($)
    await refreshQuota($, true)
    await refreshFleetPresent($)
    // first heartbeat before any timer (plan §2.5), then every 2 s
    await writeHeartbeat($)
    // statusline rewrites the snapshot every render; a slow poll keeps the pane current
    // between turns (a reload cancels the timer).
    $.clock.every(15_000, () => void refreshPet($))
    // the quota mirror: every 15 s, and only while the band or pane was drawn in the last minute (never read in a render)
    $.clock.every(15_000, () => void refreshQuota($))
    // the 全部帳號 tab's file: same rule, only while something was drawn in the last minute
    $.clock.every(15_000, () => void (Date.now() - drawnAt < QUOTA_WATCH_MS ? refreshFleetPresent($) : undefined))
    // idle animation: 2 fps, interval written as a literal (pixel-pet plan §2.5)
    $.clock.every(500, () => void stepSprite($))
    $.clock.every(2000, () => void writeHeartbeat($))
    // the integrated panel's content: first now, then every 15 s (written only when it changed, or every 30 s)
    await writePanel($)
    $.clock.every(15_000, () => void writePanel($))
    return next(e)
  })

  on('command.run', { command: 'forge-stats' }, async ($, e) => {
    const [verb, arg] = e.args.trim().split(/\s+/)
    if (verb === 'layout') {
      // P1b: `band` is the only layout; `pane` (and anything else) is refused and changes nothing
      if (arg !== 'band') return { text: t()('layoutUsage') }
      await $.store.set('layout', 'band')
      return { text: t()('layoutSet', { layout: 'band' }) }
    }
    // `/forge-stats usage` / `/forge-stats pet` open the pane on that tab (a path that needs no pointer)
    if (verb === 'usage' || verb === 'pet') {
      paneTab = verb
      if (verb === 'pet') lastCells = null
    }
    // ask for the keys first, while the composer the command came from is still empty (§13 rule 7:
    // the arrows and page keys only reach a pane that holds the keyboard; the wheel needs no focus)
    await $.ui.open({ id: PANE, title: t()('title'), focus: true })
    if (verb === 'usage') await refreshQuota($, true)
    if (verb === 'usage' || verb === 'pet') void $.ui.invalidate('ui.render')
    void refreshPet($)
    return { text: t()('opened') }
  })

  on('turn.complete', async ($, e, next) => {
    void refreshPet($)
    return next(e)
  })

  on('ui.render', { component: 'Pane', requestId: PANE }, async ($, e) => {
    const els = $.ui.resolve(e)
    const { Box, Text } = els
    // Raster paints only in the terminal (other surfaces have no cell grid): draw ASCII there
    const Raster = e.surface === 'terminal' && 'Raster' in els ? els.Raster : undefined
    const tr = t()
    const p = await read($, pet)
    // bodyColumns may run ~2 cells wider than what draws; keep a margin.
    const cols = Math.max(30, (e.props?.bodyColumns ?? 44) - 2)

    // the operation area (tab strip + key hint) is the last CONTROL_ROWS rows; the content above it keeps the rest of bodyRows
    const bodyRows = e.props.scroll.bodyRows
    const dock = e.props.placement === 'dock'
    const room = Math.max(1, bodyRows - CONTROL_ROWS)

    let sprite = p.status === 'ok' && Raster !== undefined && paneTab === 'pet' ? (p.village?.sprite ?? null) : null
    // sprite beside the stats when both fit (sprite + 2 gap + 28 text), else stacked
    const side = sprite !== null && cols >= sprite.width + 2 + 28
    let petPart = sprite === null ? petLines(p, cols, tr, Date.now()) : petLines(p, side ? cols - sprite.width - 2 : cols, tr, Date.now(), false)
    // the Raster is atomic (rule row + sprite block): when it does not fit the content area the text-only pet lines are drawn instead of a sliced Raster
    const spriteFrame0 = sprite === null ? null : halfBlockCells(sprite, spriteFrame)
    const blockRows = spriteFrame0 === null ? 0 : side ? Math.max(spriteFrame0.rows, petPart.length) : spriteFrame0.rows + 1 + petPart.length
    // not whole with the rule row: drop the rule (the tab strip names the tab) and keep the Raster; still not: the stats alone, no art
    let withRule = true
    if (sprite !== null && 1 + blockRows > room) {
      withRule = false
      if (blockRows > room) {
        sprite = null
        petPart = petLines(p, cols, tr, Date.now(), false)
      }
    } else if (sprite === null && paneTab === 'pet' && 1 + petPart.length > room) withRule = false

    const now = Date.now()
    const clockMs = Date.now()
    drawnAt = clockMs
    // a tab whose file went away is not kept: back to the pet
    if (paneTab === 'fleet' && !fleetPresent) paneTab = 'pet'
    const usage = paneTab === 'usage' ? await readUsage($, now) : null
    const fleetView = paneTab === 'fleet' ? await readFleetQuota($) : null
    const lines: Line[] = []
    if (usage !== null) {
      const age = usage.generatedAt === null ? null : Math.floor((now - usage.generatedAt) / 60_000)
      lines.push(rule(tr('usage'), cols, age === null ? undefined : tr('usageAge', { n: age })), ...usageLines(usage, cols, tr, now, { state: quotaState, nowMs: clockMs }))
    } else if (fleetView !== null) {
      const gen = fleetView.status === 'ok' ? fleetView.generatedAt : null
      lines.push(rule(tr('fleetTitle'), cols, gen === null ? undefined : tr('fleetAge', { n: Math.max(0, Math.floor((now - gen) / 60_000)) })), ...fleetLines(fleetView, cols, tr, now))
    } else {
      if (withRule) lines.push(rule(tr('pet'), cols))
      if (sprite === null) lines.push(...petPart)
    }

    const draw = (s: Seg, i: number) => {
      const k = "s" + i
      switch (s.role) {
        case 'structure':
          return <Text key={k} color={PALETTE.structure} wrap="truncate">{s.text}</Text>
        case 'idle':
          return <Text key={k} color={PALETTE.idle} wrap="truncate">{s.text}</Text>
        case 'dim':
          return <Text key={k} dimColor wrap="truncate">{s.text}</Text>
        case 'bold':
          return <Text key={k} bold {...(s.color ? { color: s.color } : {})} wrap="truncate">{s.text}</Text>
        case 'mono':
          return <Text key={k} mono wrap="truncate">{s.text}</Text>
        default:
          return <Text key={k} {...(s.color ? { color: s.color } : {})} wrap="truncate">{s.text}</Text>
      }
    }

    const row = (l: Line, k: string) => (
      <Box key={k} flexDirection="row">
        {l.map(draw)}
      </Box>
    )
    // the tab strip: Buttons where the surface has them (a press switches the tab), plain Text otherwise; the active tab bold, the other dim
    const Button = 'Button' in els ? els.Button : undefined
    const tabs: [PaneTab, string][] = [['pet', tr('tabPet')], ['usage', tr('tabUsage')], ...(fleetPresent ? [['fleet', tr('tabFleet')] as [PaneTab, string]] : [])]
    const select = (id: PaneTab) => {
      if (paneTab === id) return
      paneTab = id
      if (id === 'pet') lastCells = null
      if (id === 'usage') void refreshQuota($, true)
      void $.ui.invalidate('ui.render')
    }
    const strip = (
      <Box key="tabs" flexDirection="row" gap={2}>
        {tabs.map(([id, label]) => {
          const text = id === paneTab ? <Text bold>{label}</Text> : <Text dimColor>{label}</Text>
          return Button !== undefined ? (
            <Button key={'tab-' + id} onPress={() => select(id)}>
              {text}
            </Button>
          ) : (
            <Box key={'tab-' + id}>{text}</Box>
          )
        })}
      </Box>
    )
    let petBlock = null
    if (usage === null && sprite !== null && Raster !== undefined && spriteFrame0 !== null) {
      const frame = spriteFrame0
      lastCells = frame.cells
      const art = <Raster key={SPRITE_KEY} columns={frame.columns} rows={frame.rows} cells={frame.cells} />
      const stats = <Box flexDirection="column">{petPart.map((l, i) => row(l, 'p' + i))}</Box>
      petBlock = side ? (
        <Box flexDirection="row" gap={2}>
          {art}
          {stats}
        </Box>
      ) : (
        <Box flexDirection="column" gap={1}>
          {art}
          {stats}
        </Box>
      )
    }

    // the content window: the sprite block fits whole (checked above), so only text lines ever scroll
    const total = lines.length + (petBlock === null ? 0 : blockRows)
    paneTotal[paneTab] = total
    const win = windowOf(total, bodyRows, dock, paneScroll[paneTab])
    const shown = petBlock === null ? lines.slice(win.top, win.top + win.area) : lines
    const more = [win.above > 0 ? tr('paneMore', { n: win.above }) : '', win.below > 0 ? GLYPHS.structure.behind + ' ' + win.below : ''].filter(x => x !== '').join(' · ')

    // top to bottom: blank pad (dock, short content), the "n more" row, the content, then the operation area. An overflowing tree carries one spare row under it so the engine
    // still has a row to scroll and raises ui.scroll for the arrows (UiScrollInput.by: "an arrow a row while the engine has rows to scroll"); the hook never lets it move.
    return (
      <Box flexDirection="column">
        {Array.from({ length: win.pad }, (_, i) => <Text key={'pad' + i}> </Text>)}
        {win.indicator ? <Text key="more" dimColor wrap="truncate">{clipCells(more, cols)}</Text> : null}
        {shown.map((l, i) => row(l, 'l' + (win.top + i)))}
        {petBlock}
        {strip}
        <Text key="hint" dimColor wrap="truncate">{clipCells(tr('paneHint'), cols)}</Text>
        {win.overflow ? <Text key="spare"> </Text> : null}
      </Box>
    )
  })

  // The pane draws its own window over the content (guideline §13.3), so the person's wheel and scroll keys move the mod's offset and the engine's window stays at 0. A plugin's own
  // move (`$.ui.scroll`) is the engine's.
  on('ui.scroll', { component: 'Pane', requestId: PANE }, ($, e, next) => {
    if (e.origin.kind !== 'person') return next(e)
    const was = paneScroll[paneTab]
    const now = scrolled(was, paneTotal[paneTab], e)
    if (now.top !== was.top || now.bottom !== was.bottom) {
      paneScroll[paneTab] = now
      void $.ui.invalidate('ui.render')
    }
    return {}
  })
  // The band above the prompt: Ferris | pet | memory and brain (statusline-band plan §2.5; speed is autopilot's, B32).
  // the prompt hint line keeps the engine's text and pills; forge-stats only adds its tail (a rewritten `hint` would replace them)
  on('ui.render', { component: 'PromptHint' }, async ($, e, next) => {
    const tail = promptTail(await read($, session), t())
    if (tail === undefined) return next(e)
    // a tail a plugin above already set stays first; forge-stats' follows it
    const before = e.props.tail
    return next({ ...e, props: { ...e.props, tail: before === undefined || before === '' ? tail : before + ' · ' + tail } })
  })

  on('ui.render', { component: 'AbovePrompt' }, async ($, e, next) => {
    const props = e.props
    if (e.surface !== 'terminal' || props.hasSurvey || props.maxRows < 1) {
      return next(e)
    }
    // 01M7MBV76H: the band is at most ONE row and never a sprite (the pet's art lives only in forge-stats' own pane). With autopilot loaded (its fleet atom is
    // readable) the band draws nothing at all: autopilot-live owns the rows above the prompt, and anything drawn here would sit below its decision cards and send row
    // and push them out of view (operator 11-17: cards could not be answered without scrolling).
    if (await autopilotLoaded($)) {
      return next(e)
    }
    const { Box, Text } = $.ui.resolve(e)
    const p = await read($, pet)
    const tr = t()
    const clockMs = Date.now()
    drawnAt = clockMs
    // the quota chips (G40 §6.1): only once the mirror directory exists (design §7 rule 7), none when it holds nothing to draw
    const quotaForms = quotaState.present ? quotaBandForms(quotaBand(quotaEntries(quotaState, Math.floor(clockMs / 1000)), clockMs, tr)) : null
    // the one-line summary (TUI guideline §2.2): the pet and the quota chips; the widest form that fits, never wider than the row (bodyColumns may run ~2 wider)
    const petTag = p.status === 'ok' && p.pet !== null ? `${p.pet.name} Lv.${p.pet.level}` : null
    const parts = summaryParts(petTag, Math.max(0, props.bodyColumns - 2), quotaForms)
    // with nothing to draw the row is passed on, never left blank
    if (parts === null) return next(e)
    bandDrew = true
    return (
      <Box key="summary" flexDirection="row">
        {parts.map((s, i) => (
          <Text key={'f' + i} {...(s.color ? { color: s.color } : {})} {...(s.dim ? { dimColor: true } : {})}>
            {s.text}
          </Text>
        ))}
      </Box>
    )
  })
}
