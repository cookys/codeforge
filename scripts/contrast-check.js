#!/usr/bin/env node
// contrast-check.js — B114 dual-theme contrast gate (Fleet-Task 01M8KGMVT7TG6T9880BCGGPJFZ).
//
// Judges ANSI captures of real CC sessions (tmux 209x49, `capture-pane -e`, 256-quantized) against
// the WCAG bars the chair ruled for the pane and the statusline:
//   text (any meaningful in-frame text)      >= 4.5
//   non-text UI (gauge/bar glyphs, separators) >= 3.0   (WCAG 1.4.11)
//   rule lines (pure box-drawing U+2500-U+257F: ─ │ ━ ┃ …)   exempt
//   CC's own chrome (outside the pane frame, e.g. the bottom version row)   exempt, by id+reason list
//
// usage:
//   node scripts/contrast-check.js --self-test [--exemptions <file>]
//   node scripts/contrast-check.js [--exemptions <file>] <capture.ansi>:<dark|light> ...
//
// The theme label is decided by the real capture (which CC theme was active in the terminal); this
// script never substitutes a built-in palette for it. The theme table below is MEASURED, not
// approximated (2026-11-29, CC 2.1.332):
//   dark  bg #1e1e1e — the real 209x49 tmux capture's pane background (the chair-verified 3.67:1
//         ratio of #767676 only works out against #1e1e1e)
//   light bg #ffffff — the real light-theme capture's pane background
//   text  dark #ffffff / light #000000 — the binary's theme tables (dark text:"rgb(255,255,255)",
//         light text:"rgb(0,0,0)"), read with python3 -I + regex text:"(rgb\(…\))",inverseText:
// Every colour is judged in its TRUE form and in its 256-quantized form (tmux quantizes on the way
// out), against the true and the quantized background — all four combinations must clear the bar.
// exit: 0 = every file PASSes (exempt runs aside) · 1 = at least one FAIL · 2 = usage/IO error
'use strict'

const fs = require('fs')

// ---- theme table (measured, see header) ----
const THEMES = {
  dark: { bg: [0x1e, 0x1e, 0x1e], text: [0xff, 0xff, 0xff] },
  light: { bg: [0xff, 0xff, 0xff], text: [0x00, 0x00, 0x00] },
}
const BAR = { text: 4.5, nonText: 3.0 }

// ---- xterm-256 table (0-15 base, 16-231 6x6x6 cube, 232-255 grey ramp 8+10i) ----
const ANSI16 = [
  [0, 0, 0], [0, 95, 95], [175, 0, 0], [175, 135, 0], [0, 135, 255], [175, 0, 175], [0, 175, 175], [229, 229, 229],
  [128, 128, 128], [0, 215, 215], [255, 0, 0], [255, 255, 0], [0, 215, 255], [255, 0, 255], [0, 255, 255], [255, 255, 255],
]
const CUBE = [0, 95, 135, 175, 215, 255]
const X256 = []
for (let i = 0; i < 16; i++) X256.push(ANSI16[i])
for (let r = 0; r < 6; r++) for (let g = 0; g < 6; g++) for (let b = 0; b < 6; b++) X256.push([CUBE[r], CUBE[g], CUBE[b]])
for (let i = 0; i < 24; i++) { const v = 8 + i * 10; X256.push([v, v, v]) }

const nearest256 = (rgb) => {
  let best = null, bd = Infinity
  for (let i = 0; i < 256; i++) {
    const c = X256[i]
    const d = (c[0] - rgb[0]) ** 2 + (c[1] - rgb[1]) ** 2 + (c[2] - rgb[2]) ** 2
    if (d < bd) { bd = d; best = c }
  }
  return best
}
const hex = (rgb) => '#' + rgb.map(v => v.toString(16).padStart(2, '0')).join('')
// quantized form: a 256-palette colour is already quantized (returns itself); truecolour is not
const quantized = (rgb, is256) => (is256 ? rgb : nearest256(rgb))

// ---- WCAG relative luminance / contrast ----
const lum = (rgb) => {
  const c = rgb.map(v => { const x = v / 255; return x <= 0.03928 ? x / 12.92 : ((x + 0.055) / 1.055) ** 2.4 })
  return 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}
const ratio = (a, b) => { const [hi, lo] = [lum(a), lum(b)].sort((p, q) => q - p); return (hi + 0.05) / (lo + 0.05) }
// all four true/quantized combinations of the (fg, bg) pair must clear the bar
const minRatio = (fg, fg256, bg, bg256) =>
  Math.min(ratio(fg, bg), ratio(fg, bg256), ratio(fg256, bg), ratio(fg256, bg256))

// ---- run classification (the chair's four classes) ----
// rule: every non-space char is box-drawing U+2500-U+257F (─ │ ━ ┃ ═ …) — exempt
// non-text: every non-space char is a box-drawing/block glyph U+2500-U+25FF (gauge ▰▱, rule ─, …)
//   or punctuation used as a separator (· | / : , ···) — bar 3.0. A run that mixes rule chars with
//   separators (e.g. the statusline's " ── " + " · " delimiters sharing one colour) is still frame
//   decoration, not meaningful text. Dashes (— –) are NOT separators: a drawn dash is the "no
//   value" placeholder, it carries meaning, so it stays text.
// text: anything else (letters, digits, CJK, status marks ✗✓⊘, dashes-as-values) — bar 4.5
const ch = (c) => String.fromCodePoint(c)
const isSeparator = (c) =>
  (c >= 0x20 && c <= 0x7e && !/[A-Za-z0-9]/.test(ch(c))) || (/\p{P}/u.test(ch(c)) && !/\p{Pd}/u.test(ch(c)))
const classify = (text) => {
  const tight = text.replace(/\s/g, '')
  if (tight === '') return null
  const all = (pred) => [...tight].every(c => pred(c.codePointAt(0)))
  if (all(c => c >= 0x2500 && c <= 0x257f)) return 'rule'
  if (all(c => (c >= 0x2500 && c <= 0x25ff) || isSeparator(c))) return 'nonText'
  return 'text'
}

// ---- SGR walk ----
// state: {fg:[r,g,b], fg256:bool, bg:[r,g,b], bg256:bool, rev:bool}
const initialState = (theme) => ({ fg: [...theme.text], fg256: false, bg: [...theme.bg], bg256: false, rev: false })
const parseSgr = (params, st, theme) => {
  if (params.length === 0) { Object.assign(st, initialState(theme)); return }
  for (let i = 0; i < params.length; i++) {
    const p = params[i]
    if (p === 0) Object.assign(st, initialState(theme))
    else if (p === 7) st.rev = !st.rev
    else if (p === 39) { st.fg = [...theme.text]; st.fg256 = false }
    else if (p === 49) { st.bg = [...theme.bg]; st.bg256 = false }
    else if (p >= 30 && p <= 37) { st.fg = [...ANSI16[p - 30]]; st.fg256 = true }
    else if (p >= 90 && p <= 97) { st.fg = [...ANSI16[8 + p - 90]]; st.fg256 = true }
    else if (p >= 40 && p <= 47) { st.bg = [...ANSI16[p - 40]]; st.bg256 = true }
    else if (p >= 100 && p <= 107) { st.bg = [...ANSI16[8 + p - 100]]; st.bg256 = true }
    else if (p === 38 && params[i + 1] === 5) { i++; st.fg = [...X256[params[i + 1] % 256]]; st.fg256 = true; i++ }
    else if (p === 48 && params[i + 1] === 5) { i++; st.bg = [...X256[params[i + 1] % 256]]; st.bg256 = true; i++ }
    else if (p === 38 && params[i + 1] === 2) { i++; st.fg = [params[i + 1], params[i + 2], params[i + 3]].map(v => v % 256); st.fg256 = false; i += 3 }
    else if (p === 48 && params[i + 1] === 2) { i++; st.bg = [params[i + 1], params[i + 2], params[i + 3]].map(v => v % 256); st.bg256 = false; i += 3 }
  }
}
const walkLine = (line, theme) => {
  // yields {text, st} runs of one SGR state; other escape sequences are skipped, never kept as text
  const runs = []
  let st = initialState(theme)
  let buf = ''
  let i = 0
  const flush = () => { if (buf !== '') { runs.push({ text: buf, st: { ...st } }); buf = '' } }
  while (i < line.length) {
    if (line[i] === '\x1b' && line[i + 1] === '[') {
      // CSI: params [0-9;?]* then a final byte @-~; only the SGR final 'm' with pure digit params styles us
      let j = i + 2
      while (j < line.length && /[\d;?]/.test(line[j])) j++
      const final = line[j]
      if (final === 'm' && /^[0-9;]*$/.test(line.slice(i + 2, j))) {
        flush()
        parseSgr(line.slice(i + 2, j).split(';').map(s => (s === '' ? 0 : +s)), st, theme)
      }
      i = j + 1
      continue
    }
    if (line[i] === '\x1b' && line[i + 1] === ']') {
      let j = i + 2
      while (j < line.length && line[j] !== '\x07' && line[j] !== '\x1b') j++
      i = j + 1
      continue
    }
    buf += line[i]
    i++
  }
  flush()
  return runs
}

// ---- exemptions (id + reason, the chair's fourth class) ----
// normalize compiles the colour/text matchers; every exemption document must pass through it,
// in-file and in-memory alike (an un-normalized entry matches everything — self-test caught that).
const normalize = (doc) => {
  if (!Array.isArray(doc.exemptions)) throw new Error('exemptions: missing "exemptions" array')
  for (const e of doc.exemptions) {
    if (typeof e.id !== 'string' || typeof e.theme !== 'string' || typeof e.reason !== 'string') {
      throw new Error('exemptions: every entry needs id/theme/reason: ' + e.id)
    }
    if (e.theme !== 'dark' && e.theme !== 'light') throw new Error('exemptions: bad theme in ' + e.id)
    if (e.color === undefined && e.text === undefined) throw new Error('exemptions: ' + e.id + ' names neither colour nor text (that would exempt everything)')
    if (e.color !== undefined) e._color = String(e.color).toLowerCase()
    if (e.text !== undefined) e._re = new RegExp(e.text)
  }
  return doc
}
const loadExemptions = (path) => {
  if (!path) return { note: '', exemptions: [] }
  return normalize(JSON.parse(fs.readFileSync(path, 'utf8')))
}
const exemptMatch = (doc, theme, fg, text) => {
  for (const e of doc.exemptions) {
    if (e.theme !== theme) continue
    if (e._color !== undefined && e._color !== hex(fg)) continue
    if (e._re !== undefined && !e._re.test(text)) continue
    return e
  }
  return null
}

// ---- judge one capture ----
const judge = (content, themeName, exemptDoc) => {
  const theme = THEMES[themeName]
  const fails = []
  const rows = []
  const used = new Set()
  let judged = 0, exempted = 0
  for (const [row, line] of content.split('\n').entries()) {
    for (const run of walkLine(line, theme)) {
      const cls = classify(run.text)
      if (cls === null) continue
      const st = run.st
      const rev = st.rev
      const fg = rev ? st.bg : st.fg
      const fg256 = rev ? st.bg256 : st.fg256
      const bg = rev ? st.fg : st.bg
      const bgQ = quantized(bg, rev ? st.fg256 : st.bg256)
      const fgQ = quantized(fg, fg256)
      const ex = cls === 'rule' ? null : exemptMatch(exemptDoc, themeName, fg, run.text)
      if (cls === 'rule') continue // exempt by class: pure rule lines
      const need = BAR[cls]
      if (ex) { used.add(ex.id); exempted++; continue }
      judged++
      const r = minRatio(fg, fgQ, bg, bgQ)
      rows.push({ row: row + 1, cls, fg: hex(fg), bg: hex(bg), ratio: r, need, sample: run.text.slice(0, 24) })
      if (r < need) {
        fails.push({ row: row + 1, cls, fg: hex(fg), bg: hex(bg), ratio: r, need, sample: run.text.slice(0, 24) })
      }
    }
  }
  return { theme: themeName, judged, exempted, used: [...used], fails, rows }
}

const sample = (s) => JSON.stringify(s.replace(/\s+/g, ' ').trim().slice(0, 24))

const main = () => {
  const args = process.argv.slice(2)
  const selfTest = args.includes('--self-test')
  const rowsFlag = args.includes('--rows') // per-row contrast values (B120: PM 01M8N7WWHSZ wants every row's ratio attached)
  const argsRest = args.filter(a => a !== '--self-test' && a !== '--rows')
  let exemptPath = null
  const files = []
  for (let i = 0; i < argsRest.length; i++) {
    if (argsRest[i] === '--exemptions') { exemptPath = argsRest[++i]; continue }
    const sep = argsRest[i].lastIndexOf(':')
    if (sep <= 0 || (argsRest[i].slice(sep + 1) !== 'dark' && argsRest[i].slice(sep + 1) !== 'light')) {
      console.error('usage: contrast-check.js [--self-test] [--exemptions <file>] <capture.ansi>:<dark|light> ...')
      process.exit(2)
    }
    files.push([argsRest[i].slice(0, sep), argsRest[i].slice(sep + 1)])
  }
  const exemptDoc = loadExemptions(exemptPath)
  let rc = 0

  if (selfTest) {
    // reverse probe, in memory (never touches the repo goldens): a capture carrying a failing pair
    // MUST be refused, a clean one MUST pass, and the exemption must be consumed where it is named.
    const bad = [
      '\x1b[38;5;238m配額重設\x1b[0m',           // #585858 text on dark: 2.34 < 4.5 -> must FAIL
      '\x1b[38;5;238m▰▱\x1b[0m',                  // same colour as non-text: 2.34 < 3.0 -> must FAIL
    ].join('\n')
    const good = [
      '\x1b[38;5;242m▰▱▱\x1b[0m',                 // #6c6c6c gauge on dark: 3.17 >= 3.0
      '\x1b[38;5;242m · \x1b[0m',                  // #6c6c6c separator: 3.17 >= 3.0
      '待決 2 張',                                 // default theme text on dark: 17.4:1
      '\x1b[38;5;240m─\x1b[0m'.repeat(8),          // rule line, any colour: exempt
    ].join('\n')
    const withExemption = '\x1b[38;5;242mv2.1.332 按 ctrl+c 結束\x1b[0m' // #6c6c6c with the version: exempted by the id
    const probeExemptions = normalize({ note: 'probe', exemptions: [{ id: 'probe-cc', theme: 'dark', color: '#6c6c6c', text: 'v\\d+\\.\\d+\\.\\d+', reason: 'probe' }] })
    const badR = judge(bad, 'dark', probeExemptions)
    const goodR = judge(good, 'dark', probeExemptions)
    const exR = judge(withExemption, 'dark', probeExemptions)
    if (badR.fails.length !== 2) { console.error(`self-test FAIL: bad capture gave ${badR.fails.length} fails, expected 2 (the gate is blind)`); process.exit(1) }
    if (goodR.fails.length !== 0) { console.error('self-test FAIL: clean capture judged failing: ' + JSON.stringify(goodR.fails)); process.exit(1) }
    if (exR.fails.length !== 0 || !exR.used.includes('probe-cc')) { console.error('self-test FAIL: exemption was not consumed'); process.exit(1) }
    console.log('contrast-check: self-test ok (failing pair refused, clean capture passed, exemption consumed)')
  }

  for (const [file, themeName] of files) {
    let content
    try { content = fs.readFileSync(file, 'utf8') } catch (e) { console.error(`contrast-check: cannot read ${file}: ${e.message}`); rc = 2; continue }
    const r = judge(content, themeName, exemptDoc)
    const theme = THEMES[themeName]
    console.log(`contrast-check: ${file} [theme=${themeName}, bg ${hex(theme.bg)} true / ${hex(quantized(theme.bg, false))} 256]`)
    for (const f of r.fails) {
      console.log(`  FAIL row=${f.row} class=${f.cls === 'text' ? '文字' : '非文字UI'} fg=${f.fg} bg=${f.bg} ratio=${f.ratio.toFixed(2)} need=${f.need} text=${sample(f.sample)}`)
    }
    if (rowsFlag) {
      for (const w of r.rows) {
        console.log(`  ROW row=${w.row} class=${w.cls === 'text' ? '文字' : '非文字UI'} fg=${w.fg} bg=${w.bg} ratio=${w.ratio.toFixed(2)} need=${w.need} text=${sample(w.sample)}`)
      }
    }
    for (const id of r.used) console.log(`  EXEMPT id=${id} reason=${exemptDoc.exemptions.find(e => e.id === id).reason}`)
    if (r.fails.length > 0) {
      console.log(`  verdict: FAIL (${r.fails.length} failing runs, ${r.judged} judged, ${r.exempted} exempt)`)
      rc = 1
    } else {
      console.log(`  verdict: PASS (${r.judged} judged, ${r.exempted} exempt, 0 fail)`)
    }
  }
  process.exit(rc)
}

if (require.main === module) main()
module.exports = { judge, THEMES, BAR, classify, minRatio, hex }
