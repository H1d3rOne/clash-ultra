import assert from 'node:assert/strict'
import test from 'node:test'

import {
  applySortPreferences,
  SORT_KEYS,
} from '../src/components/proxy/node-sort-preference.ts'

test('shared preferences override only sort for exactly one profile, port, and group', () => {
  const local = { Same: { sortType: 1, open: true, filterText: 'keep' } }
  const fallback = { sortType: 0, open: false, filterText: '' }
  const prefs = [
    { profileUid: 'R', group: 'Same', sortBy: 'name' },
    { profileUid: 'R', portId: 'A', group: 'Same', sortBy: 'speed' },
    { profileUid: 'R', portId: 'B', group: 'Same', sortBy: 'default' },
    { profileUid: 'S', portId: 'A', group: '__proto__', sortBy: 'speed' },
  ]
  const read = (uid, port) =>
    applySortPreferences(
      local,
      fallback,
      JSON.parse(JSON.stringify(prefs)),
      uid,
      port,
    )
  assert.deepEqual(SORT_KEYS, ['default', 'latency', 'name', 'speed'])
  assert.deepEqual(read('R', 'A').Same, { ...local.Same, sortType: 3 })
  assert.equal(read('R', 'B').Same.sortType, 0)
  assert.equal(read('R').Same.sortType, 2)
  assert.equal(read('S', 'A').Same, local.Same)
  assert.equal(read('S', 'A')['__proto__'].sortType, 3)
  assert.equal(read('R', 'A')['__proto__'], undefined)
  assert.equal(local.Same.sortType, 1)
})
