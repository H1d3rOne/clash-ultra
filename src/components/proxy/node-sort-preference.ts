import type { ProxySortType } from './use-filter-sort'
import type { HeadState } from './use-head-state'

export const SORT_KEYS = ['default', 'latency', 'name', 'speed'] as const

export function applySortPreferences(
  local: Record<string, HeadState>,
  fallback: HeadState,
  preferences?: INodeSortPreference[],
  profileUid?: string,
  portId?: string,
): Record<string, HeadState> {
  const merged: Record<string, HeadState> = Object.assign(
    Object.create(null),
    local,
  )
  if (profileUid) {
    for (const pref of preferences ?? []) {
      if (pref.profileUid !== profileUid || pref.portId !== portId) continue
      const sortType = SORT_KEYS.indexOf(pref.sortBy)
      if (sortType < 0) continue
      const state = merged[pref.group] ?? fallback
      if (state.sortType !== sortType) {
        merged[pref.group] = { ...state, sortType: sortType as ProxySortType }
      }
    }
  }
  return merged
}
