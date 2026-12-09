import parseUri from '@/utils/uri-parser'

const NODE_URI_SCHEMES = [
  'ss',
  'ssr',
  'vmess',
  'vless',
  'trojan',
  'anytls',
  'hysteria2',
  'hy2',
  'hysteria',
  'hy',
  'tuic',
  'wireguard',
  'wg',
  'http',
  'https',
  'socks5',
  'socks',
]

const NODE_URI_RE = new RegExp(
  `(?:^|\\s)((?:${NODE_URI_SCHEMES.join('|')}):\\/\\/[^\\s]+)`,
  'gi',
)

const tryDecodeURIComponent = (value: string) => {
  try {
    return decodeURIComponent(value)
  } catch {
    return value
  }
}

const decodeBase64Text = (text: string) => {
  const normalized = text
    .trim()
    .replace(/[\r\n\s]/g, '')
    .replace(/-/g, '+')
    .replace(/_/g, '/')

  if (!normalized) return null

  const padLen = normalized.length % 4
  const padded = padLen === 0 ? normalized : normalized + '='.repeat(4 - padLen)

  try {
    const binary = atob(padded)
    const bytes = Uint8Array.from(binary, (char) => char.charCodeAt(0))
    return new TextDecoder('utf-8', { fatal: false }).decode(bytes)
  } catch {
    try {
      return atob(padded)
    } catch {
      return null
    }
  }
}

const getClipboardImportContents = (text: string) => {
  const contents = new Set<string>()
  const queue = [text]

  for (let index = 0; index < queue.length; index += 1) {
    const content = queue[index]?.trim()
    if (!content || contents.has(content)) continue

    contents.add(content)

    const decoded = decodeBase64Text(content)?.trim()
    if (decoded && decoded !== content && !contents.has(decoded)) {
      queue.push(decoded)
    }
  }

  return contents
}

// 裸 http(s) 代理端点：非标准端口、无路径/查询。
const isBareProxyEndpointUrl = (parsed: URL) =>
  !!parsed.port &&
  ![80, 443].includes(Number(parsed.port)) &&
  (parsed.pathname === '' || parsed.pathname === '/') &&
  !parsed.search

// http(s) 分享链接是否是节点而不是订阅链接。
const isHttpProxyNodeUrl = (parsed: URL) => {
  const hasPath = parsed.pathname !== '' && parsed.pathname !== '/'
  return (
    !!parsed.hash ||
    isBareProxyEndpointUrl(parsed) ||
    ((!!parsed.username || !!parsed.password) && !hasPath && !parsed.search)
  )
}

const isSafeNodeCandidate = (candidate: string) => {
  const schemeMatch = candidate.match(/^([a-z][a-z0-9+.-]*):\/\//i)
  if (!schemeMatch) return false

  const scheme = schemeMatch[1].toLowerCase()
  if (scheme !== 'http' && scheme !== 'https') return true

  try {
    return isHttpProxyNodeUrl(new URL(candidate))
  } catch {
    return false
  }
}

const expandCandidates = (value: string) => {
  const candidates: string[] = []
  const push = (input: string) => {
    const candidate = input.trim()
    if (candidate && !candidates.includes(candidate)) candidates.push(candidate)
    const compact = candidate.replace(/\s+/g, '')
    if (compact && compact !== candidate && !candidates.includes(compact)) {
      candidates.push(compact)
    }
  }

  push(value)
  for (let depth = 0; depth < 4; depth += 1) {
    let decodedAny = false
    for (const base of [...candidates]) {
      const decoded = tryDecodeURIComponent(base).trim()
      if (decoded !== base && !candidates.includes(decoded)) {
        push(decoded)
        decodedAny = true
      }
    }
    if (!decodedAny) break
  }

  return candidates
}

const detectSubscriptionLink = (text: string) => {
  for (const content of getClipboardImportContents(text)) {
    for (const candidate of expandCandidates(content)) {
      if (/^https?:\/\//i.test(candidate)) {
        try {
          if (!isHttpProxyNodeUrl(new URL(candidate))) return true
        } catch {
          // 继续检查其他候选
        }
        continue
      }

      if (/^(?:clash|clash-ultra):\/\//i.test(candidate)) return true

      if (
        /<html|<!doctype|document\.location|location\.href|<meta/i.test(
          candidate,
        ) &&
        /https?:\/\//i.test(candidate)
      ) {
        return true
      }
    }
  }

  return false
}

const splitProxyCandidates = (text: string) => {
  const candidates: string[] = []

  for (const content of getClipboardImportContents(text)) {
    for (const line of content.split(/\r?\n/)) {
      const trimmed = line.trim()
      if (NODE_URI_RE.test(trimmed)) candidates.push(trimmed)
      NODE_URI_RE.lastIndex = 0
    }

    NODE_URI_RE.lastIndex = 0
    let match: RegExpExecArray | null
    while ((match = NODE_URI_RE.exec(content))) {
      if (match[1]) candidates.push(match[1].trim())
    }
  }

  return [...new Set(candidates)]
}

const getProxyFingerprint = (proxy: IProxyConfig) =>
  [
    proxy.type,
    proxy.server,
    proxy.port,
    proxy.uuid,
    proxy.password,
    proxy.cipher,
  ].join('|')

export const createUniqueProxyName = (
  name: string | undefined,
  usedNames: Set<string>,
) => {
  const base = name?.trim() || 'Clipboard Node'
  if (!usedNames.has(base)) {
    usedNames.add(base)
    return base
  }

  let index = 2
  while (usedNames.has(`${base} ${index}`)) index += 1
  const nextName = `${base} ${index}`
  usedNames.add(nextName)
  return nextName
}

/**
 * 解析剪贴板中的裸节点分享链接。只接受 ss/ssr/vmess/vless/trojan/anytls/
 * hysteria/hy2/tuic/wireguard/http/socks 等分享 URI；订阅链接、软跳转、Base64
 * 包裹的订阅链接一律拒绝。
 */
export const parseClipboardBareNodes = (
  text: string,
  existingNames: Iterable<string> = [],
): IProxyConfig[] => {
  if (!text.trim()) return []
  if (detectSubscriptionLink(text)) {
    throw new Error('这里只能导入裸节点，不支持订阅链接')
  }

  const proxies: IProxyConfig[] = []
  const usedNames = new Set(existingNames)
  const usedFingerprints = new Set<string>()

  for (const candidate of splitProxyCandidates(text)) {
    if (!isSafeNodeCandidate(candidate)) continue

    try {
      const proxy = parseUri(candidate)
      const fingerprint = getProxyFingerprint(proxy)
      if (usedFingerprints.has(fingerprint)) continue

      usedFingerprints.add(fingerprint)
      proxies.push({
        ...proxy,
        name: createUniqueProxyName(proxy.name, usedNames),
      })
    } catch (error) {
      console.warn('[Bare Node Import] parse node failed:', candidate, error)
    }
  }

  return proxies
}
