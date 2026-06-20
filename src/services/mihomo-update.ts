import { fetch } from '@tauri-apps/plugin-http'
import type { CoreUpdaterChannel, MihomoVersion } from 'tauri-plugin-mihomo-api'

import { compareVersions, extractSemver, normalizeVersion } from './update'

export type MihomoUpdateChannel = Exclude<CoreUpdaterChannel, 'auto'>

export interface MihomoUpdateInfo {
  channel: MihomoUpdateChannel
  currentVersion: string
  latestVersion: string
  available: boolean
}

const MIHOMO_VERSION_URLS: Record<MihomoUpdateChannel, string> = {
  release:
    'https://github.com/MetaCubeX/mihomo/releases/latest/download/version.txt',
  alpha:
    'https://github.com/MetaCubeX/mihomo/releases/download/Prerelease-Alpha/version.txt',
}

const cleanVersion = (version?: string | null) =>
  version?.trim().replace(/^Mihomo\s+Meta\s+/i, '') ?? ''

const normalizeComparableVersion = (
  version: string,
  channel: MihomoUpdateChannel,
) => {
  const cleaned = cleanVersion(version)

  if (channel === 'alpha') {
    const alpha = cleaned.match(/alpha-[0-9a-f]+/i)?.[0]
    return alpha?.toLowerCase() ?? cleaned.toLowerCase()
  }

  return normalizeVersion(extractSemver(cleaned) ?? cleaned) ?? cleaned
}

export const resolveMihomoUpdateChannel = (
  clashCore?: string | null,
  current?: MihomoVersion | null,
): MihomoUpdateChannel => {
  const core = clashCore?.toLowerCase() ?? ''
  const version = current?.version?.toLowerCase() ?? ''

  return core.includes('alpha') || version.includes('alpha')
    ? 'alpha'
    : 'release'
}

export const fetchLatestMihomoVersion = async (
  channel: MihomoUpdateChannel,
) => {
  const response = await fetch(MIHOMO_VERSION_URLS[channel], {
    method: 'GET',
    cache: 'no-store',
    connectTimeout: 15_000,
    maxRedirections: 10,
    headers: {
      accept: 'text/plain,*/*',
      'cache-control': 'no-cache',
    },
  })

  if (!response.ok) {
    throw new Error(
      `Failed to fetch latest Mihomo ${channel} version: ${response.status}`,
    )
  }

  return cleanVersion(await response.text())
}

export const isMihomoUpdateAvailable = (
  channel: MihomoUpdateChannel,
  currentVersion: string,
  latestVersion: string,
) => {
  const current = normalizeComparableVersion(currentVersion, channel)
  const latest = normalizeComparableVersion(latestVersion, channel)

  if (!current || !latest) return false

  if (channel === 'release') {
    const comparison = compareVersions(latest, current)
    if (comparison !== null) return comparison > 0
  }

  return latest !== current
}

export const buildMihomoUpdateInfo = (
  current: MihomoVersion,
  latestVersion: string,
  channel: MihomoUpdateChannel,
): MihomoUpdateInfo => {
  const currentVersion = cleanVersion(current.version)

  return {
    channel,
    currentVersion,
    latestVersion,
    available: isMihomoUpdateAvailable(channel, currentVersion, latestVersion),
  }
}
