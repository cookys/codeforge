import { expect, test } from 'claude-code/testing'

import { fleetSummaryFilePath, parseFleetFile, readFleetFile } from '../hooks/model'

// fake data in the shape autopilot's writeFleetSummaryFile writes (schema + FleetSummary fields)
const DOC = { schema: 'autopilot.fleet/1', v: 1, fetchedMs: 999_000, error: null, capped: 0, totals: { needYou: 1, failed: 1, stuck: 2, running: 4, waiting: 11 }, lanes: [], topStuck: null }
const PATH = '/h/.autopilot/state/fleet.json'

function fakeFs(files: Record<string, string>) {
  return {
    stat: async (p: string) => (p in files ? { isLink: false, kind: 'file', size: files[p]!.length } : undefined),
    read: async (p: string) => {
      if (!(p in files)) throw new Error('ENOENT')
      return files[p]
    },
  }
}

test('a valid fleet.json is the same summary the atom gave', async () => {
  const got = await readFleetFile(fakeFs({ [PATH]: JSON.stringify(DOC) }), PATH)
  expect(got).toEqual({ v: 1, fetchedMs: 999_000, error: null, totals: DOC.totals })
})

test('a missing file is no summary', async () => {
  expect(await readFleetFile(fakeFs({}), PATH)).toBe(null)
  expect(parseFleetFile(null)).toBe(null)
})

test('a schema that is missing or not autopilot.fleet/1 is no summary', () => {
  const { schema: _s, ...noSchema } = DOC
  for (const bad of [noSchema, { ...DOC, schema: 'autopilot.fleet/2' }, { ...DOC, schema: 1 }, { ...DOC, v: 2 }]) expect(parseFleetFile(JSON.stringify(bad))).toBe(null)
})

test('bad JSON is no summary', async () => {
  for (const bad of ['{', '', 'null', '[]', '3']) expect(parseFleetFile(bad)).toBe(null)
  expect(await readFleetFile(fakeFs({ [PATH]: '{"schema":' }), PATH)).toBe(null)
})

test('AUTOPILOT_HOME wins over HOME for the path', () => {
  expect(fleetSummaryFilePath({ AUTOPILOT_HOME: '/ap/', HOME: '/h' })).toBe('/ap/state/fleet.json')
  expect(fleetSummaryFilePath({ HOME: '/h/' })).toBe('/h/.autopilot/state/fleet.json')
  expect(fleetSummaryFilePath({})).toBe(null)
})
