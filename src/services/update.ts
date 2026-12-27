import { invoke } from '@tauri-apps/api/core'
import { type CheckOptions, Update } from '@tauri-apps/plugin-updater'

import { version as appVersion } from '@root/package.json'

export type VersionParts = {
  main: number[]
  pre: (number | string)[]
}

const SEMVER_FULL_REGEX =
  /^\d+(?:\.\d+){1,2}(?:-[0-9A-Za-z.-]+)?(?:\+[0-9A-Za-z.-]+)?$/
const SEMVER_SEARCH_REGEX =
  /v?\d+(?:\.\d+){1,2}(?:-[0-9A-Za-z.-]+)?(?:\+[0-9A-Za-z.-]+)?/i

export const normalizeVersion = (
  input: string | null | undefined,
): string | null => {
  if (typeof input !== 'string') return null
  const trimmed = input.trim()
  if (!trimmed) return null
  return trimmed.replace(/^v/i, '')
}

export const ensureSemver = (
  input: string | null | undefined,
): string | null => {
  const normalized = normalizeVersion(input)
  if (!normalized) return null
  return SEMVER_FULL_REGEX.test(normalized) ? normalized : null
}

export const extractSemver = (
  input: string | null | undefined,
): string | null => {
  if (typeof input !== 'string') return null
  const match = input.match(SEMVER_SEARCH_REGEX)
  if (!match) return null
  return normalizeVersion(match[0])
}

export const splitVersion = (version: string | null): VersionParts | null => {
  if (!version) return null
  const [mainPart, preRelease] = version.split('-')
  const main = mainPart
    .split('.')
    .map((part) => Number.parseInt(part, 10))
    .map((num) => (Number.isNaN(num) ? 0 : num))

  const pre =
    preRelease?.split('.').map((token) => {
      const numeric = Number.parseInt(token, 10)
      return Number.isNaN(numeric) ? token : numeric
    }) ?? []

  return { main, pre }
}

const compareVersionParts = (a: VersionParts, b: VersionParts): number => {
  const length = Math.max(a.main.length, b.main.length)
  for (let i = 0; i < length; i += 1) {
    const diff = (a.main[i] ?? 0) - (b.main[i] ?? 0)
    if (diff !== 0) return diff > 0 ? 1 : -1
  }

  if (a.pre.length === 0 && b.pre.length === 0) return 0
  if (a.pre.length === 0) return 1
  if (b.pre.length === 0) return -1

  const preLen = Math.max(a.pre.length, b.pre.length)
  for (let i = 0; i < preLen; i += 1) {
    const aToken = a.pre[i]
    const bToken = b.pre[i]
    if (aToken === undefined) return -1
    if (bToken === undefined) return 1

    if (typeof aToken === 'number' && typeof bToken === 'number') {
      if (aToken > bToken) return 1
      if (aToken < bToken) return -1
      continue
    }

    if (typeof aToken === 'number') return -1
    if (typeof bToken === 'number') return 1

    if (aToken > bToken) return 1
    if (aToken < bToken) return -1
  }

  return 0
}

export const compareVersions = (
  a: string | null,
  b: string | null,
): number | null => {
  const partsA = splitVersion(a)
  const partsB = splitVersion(b)
  if (!partsA || !partsB) return null
  return compareVersionParts(partsA, partsB)
}

export const resolveRemoteVersion = (
  update: Update | null | undefined,
): string | null => {
  if (!update) return null

  const versionText = typeof update.version === 'string' ? update.version : ''
  const primary = ensureSemver(versionText)
  if (primary) return primary

  const fallbackPrimary = extractSemver(versionText)
  if (fallbackPrimary) return fallbackPrimary

  const raw = update.rawJson
  if (!raw || typeof raw !== 'object') return null

  const rawVersion = ensureSemver(
    typeof raw.version === 'string' ? raw.version : null,
  )
  if (rawVersion) return rawVersion

  const tagVersion = extractSemver(
    typeof raw.tag_name === 'string' ? raw.tag_name : null,
  )
  if (tagVersion) return tagVersion

  const nameVersion = extractSemver(
    typeof raw.name === 'string' ? raw.name : null,
  )
  if (nameVersion) return nameVersion

  return null
}

const localVersionNormalized = normalizeVersion(appVersion)

/** 端口代理 -> 客户端连接地址；监听占位符归一到回环。 */
const normalizeProxyHost = (listen?: string | null, fallback = '127.0.0.1') => {
  const host = listen?.trim() || fallback
  return ['0.0.0.0', '::', '*', '[::]'].includes(host) ? '127.0.0.1' : host
}

/** 端口代理 -> 代理 URL */
const portProxyUrl = (
  item: Pick<IVergePortProxy, 'enabled' | 'listen' | 'port' | 'type'>,
): string | undefined => {
  if (!item.enabled || !item.port) return undefined
  const port = Number(item.port)
  if (!Number.isFinite(port) || port <= 0 || port > 65535) return undefined
  const host = normalizeProxyHost(item.listen)
  const scheme = item.type === 'socks' ? 'socks5' : 'http'
  return `${scheme}://${host}:${port}`
}

/** 按「更新入口」配置解析更新代理地址。
 *  entry 为一个具体选择：
 *    - "direct"        直连（undefined）
 *    - "accel"         加速前缀（不走本地代理，改用配置的 URL 前缀）
 *    - "port:<id>"     指定的某个已启用端口代理
 *    - "kernel"        内核 mixed port（系统代理 / TUN 共用）
 *    - 空 / 旧值 "current"  按当前模式兜底（端口代理取第一个，其余走内核）
 */
export const resolveUpdateProxy = (
  proxyHost?: string | null,
  mixedPort?: number | null,
  options?: {
    entry?: string | null
    enableTunMode?: boolean
    enableSystemProxy?: boolean
    portProxies?: IVergePortProxy[] | null
  },
): string | undefined => {
  const entry = options?.entry?.trim() || ''

  if (entry.toLowerCase() === 'direct' || entry.toLowerCase() === 'accel') {
    return undefined
  }

  // 指定某个具体端口代理：按 id 精确匹配（必须仍启用）
  if (entry.toLowerCase().startsWith('port:')) {
    const id = entry.slice(entry.indexOf(':') + 1)
    const chosen = options?.portProxies?.find(
      (item) => item.id === id && item.enabled && item.port,
    )
    return chosen ? portProxyUrl(chosen) : undefined
  }

  // 明确指定内核 mixed port
  if (
    entry === 'kernel' ||
    entry === 'system' ||
    entry === 'tun' ||
    entry === 'current'
  ) {
    const port = Number(mixedPort)
    if (!Number.isFinite(port) || port <= 0 || port > 65535) return undefined
    return `http://${normalizeProxyHost(proxyHost)}:${port}`
  }

  // 未配置（空）：按当前模式兜底
  if (!options?.enableTunMode && !options?.enableSystemProxy) {
    const chosen = options?.portProxies?.find(
      (item) => item.enabled && item.port,
    )
    if (chosen) return portProxyUrl(chosen)
  }

  const port = Number(mixedPort)
  if (!Number.isFinite(port) || port <= 0 || port > 65535) return undefined
  return `http://${normalizeProxyHost(proxyHost)}:${port}`
}

/** 规范化加速前缀：仅 https，统一以 `/` 结尾，与后端校验保持一致 */
export const normalizeAccelPrefix = (
  raw: string | null | undefined,
): string | undefined => {
  const trimmed = raw?.trim().replace(/\/+$/, '')
  if (!trimmed) return undefined
  try {
    const url = new URL(trimmed)
    if (url.protocol !== 'https:' || !url.hostname) return undefined
    return `${trimmed}/`
  } catch {
    return undefined
  }
}

interface UpdateCheckMetadata {
  rid: number
  currentVersion: string
  version: string
  date?: string
  body?: string
  rawJson: Record<string, unknown>
}

export type UpdateCheckOptions = CheckOptions & {
  /** 更新加速前缀，如 https://edgeone.gh-proxy.com/ */
  accelPrefix?: string | null
}

export const checkUpdateSafe = async (
  options?: UpdateCheckOptions,
): Promise<Update | null> => {
  const checkOnce = async () => {
    const metadata = await invoke<UpdateCheckMetadata | null>(
      'check_update_with_options',
      {
        proxy: options?.proxy,
        accelPrefix: options?.accelPrefix?.trim() || null,
      },
    )
    return metadata ? new Update(metadata) : null
  }
  let result: Update | null
  try {
    result = await checkOnce()
  } catch {
    // 网络抖动时自动重试一次，避免偶发失败直接弹错误
    await new Promise((resolve) => setTimeout(resolve, 800))
    result = await checkOnce()
  }
  if (!result) return null

  const remoteVersion = resolveRemoteVersion(result)
  const comparison = compareVersions(remoteVersion, localVersionNormalized)

  if (comparison !== null && comparison <= 0) {
    try {
      await result.close()
    } catch (err) {
      console.warn('[updater] failed to close stale update resource', err)
    }
    return null
  }

  return result
}

export type { CheckOptions }
