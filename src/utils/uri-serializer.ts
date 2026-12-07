type RawProxy = Record<string, any>
type QueryPair = [string, unknown]

const str = (value: unknown): string | undefined => {
  if (value === undefined || value === null) return undefined
  const text = String(value).trim()
  return text ? text : undefined
}

const firstString = (value: unknown): string | undefined => {
  if (Array.isArray(value)) return str(value[0])
  return str(value)
}

const base64Encode = (value: string): string => {
  const bytes = new TextEncoder().encode(value)
  let binary = ''
  for (const byte of bytes) binary += String.fromCharCode(byte)
  return btoa(binary)
}

const encodeHost = (server: unknown): string => {
  const host = str(server)
  if (!host) throw new Error('节点缺少 server')
  return host.includes(':') && !host.startsWith('[') ? `[${host}]` : host
}

const portOf = (proxy: RawProxy, fallback: number): number => {
  const port = Number(proxy.port)
  return Number.isInteger(port) && port >= 1 && port <= 65535 ? port : fallback
}

const encodeBasicAuth = (username: unknown, password: unknown): string => {
  const user = str(username)
  const pass = str(password)
  if (user && pass) {
    return `${encodeURIComponent(user)}:${encodeURIComponent(pass)}`
  }
  if (user) return encodeURIComponent(user)
  if (pass) return `:${encodeURIComponent(pass)}`
  return ''
}

const buildQuery = (pairs: QueryPair[]): string => {
  const parts: string[] = []
  for (const [key, raw] of pairs) {
    let value: string | undefined
    if (raw === undefined || raw === null || raw === '' || raw === false) {
      continue
    }
    if (Array.isArray(raw)) {
      const items = raw.map((item) => str(item)).filter(Boolean) as string[]
      value = items.length > 0 ? items.join(',') : undefined
    } else if (typeof raw === 'boolean') {
      value = raw ? 'true' : 'false'
    } else {
      value = str(raw)
    }
    if (value === undefined) continue
    parts.push(`${encodeURIComponent(key)}=${encodeURIComponent(value)}`)
  }
  return parts.join('&')
}

const buildUri = (
  scheme: string,
  proxy: RawProxy,
  defaultPort: number,
  auth: string,
  pairs: QueryPair[],
  name: unknown,
): string => {
  const host = encodeHost(proxy.server)
  const authority = `${auth ? `${auth}@` : ''}${host}:${portOf(proxy, defaultPort)}`
  const query = buildQuery(pairs)
  const label = str(name) ?? scheme.toUpperCase()
  return `${scheme}://${authority}${query ? `?${query}` : ''}#${encodeURIComponent(label)}`
}

const transportForTrojanLike = (proxy: RawProxy): QueryPair[] => {
  switch (proxy.network) {
    case 'ws': {
      const opts = proxy['ws-opts'] ?? {}
      return [
        ['type', opts['v2ray-http-upgrade'] ? 'httpupgrade' : 'ws'],
        ['host', firstString(opts.headers?.Host)],
        ['path', str(opts.path)],
      ]
    }
    case 'http': {
      const opts = proxy['http-opts'] ?? {}
      return [
        ['type', 'http'],
        ['host', firstString(opts.headers?.Host)],
        ['path', firstString(opts.path)],
      ]
    }
    case 'h2': {
      const opts = proxy['h2-opts'] ?? {}
      return [
        ['type', 'h2'],
        ['host', str(opts.host)],
        ['path', str(opts.path)],
      ]
    }
    case 'grpc': {
      return [
        ['type', 'grpc'],
        ['path', str(proxy['grpc-opts']?.['grpc-service-name'])],
      ]
    }
    case 'tcp':
      return [['type', 'tcp']]
    default:
      return []
  }
}

const commonTlsPairs = (proxy: RawProxy): QueryPair[] => [
  ['sni', str(proxy.sni) ?? str(proxy.servername)],
  ['alpn', proxy.alpn],
  ['skip-cert-verify', proxy['skip-cert-verify']],
  ['fp', str(proxy['client-fingerprint'])],
  ['fingerprint', str(proxy.fingerprint)],
]

const serializeSs = (proxy: RawProxy): string => {
  const cipher = str(proxy.cipher)
  const password = str(proxy.password)
  if (!cipher || !password) throw new Error('SS 节点缺少 cipher/password')

  const pairs: QueryPair[] = []
  const opts = proxy['plugin-opts'] ?? {}
  const plugin = str(proxy.plugin)
  if (plugin === 'obfs') {
    const parts = ['obfs-local']
    if (str(opts.mode)) parts.push(`obfs=${opts.mode}`)
    if (str(opts.host)) parts.push(`obfs-host=${opts.host}`)
    pairs.push(['plugin', parts.join(';')])
  } else if (plugin === 'v2ray-plugin') {
    const parts = ['v2ray-plugin', `mode=${str(opts.mode) ?? 'websocket'}`]
    if (str(opts.host)) parts.push(`host=${opts.host}`)
    if (str(opts.path)) parts.push(`path=${opts.path}`)
    if (opts.tls !== undefined) parts.push(`tls=${opts.tls}`)
    pairs.push(['plugin', parts.join(';')])
  }
  if (proxy['udp-over-tcp']) pairs.push(['uot', true])
  if (proxy.tfo) pairs.push(['tfo', true])

  return buildUri(
    'ss',
    proxy,
    8388,
    base64Encode(`${cipher}:${password}`),
    pairs,
    proxy.name,
  )
}

const serializeSsr = (proxy: RawProxy): string => {
  const server = str(proxy.server)
  const password = str(proxy.password)
  if (!server || !password) throw new Error('SSR 节点缺少 server/password')

  const inner = [
    server.replace(/^\[/, '').replace(/\]$/, ''),
    portOf(proxy, 8388),
    str(proxy.protocol) ?? 'origin',
    str(proxy.cipher) ?? 'none',
    str(proxy.obfs) ?? 'plain',
    base64Encode(password),
  ].join(':')

  const query = buildQuery([
    ['remarks', base64Encode(str(proxy.name) ?? 'SSR')],
    [
      'protoparam',
      proxy['protocol-param']
        ? base64Encode(proxy['protocol-param'])
        : undefined,
    ],
    [
      'obfsparam',
      proxy['obfs-param'] ? base64Encode(proxy['obfs-param']) : undefined,
    ],
  ])

  return `ssr://${base64Encode(`${inner}/?${query}`)}`
}

const serializeVmess = (proxy: RawProxy): string => {
  const server = str(proxy.server)
  const uuid = str(proxy.uuid)
  if (!server || !uuid) throw new Error('VMess 节点缺少 server/uuid')

  const payload: Record<string, any> = {
    v: '2',
    ps: str(proxy.name) ?? 'VMess',
    add: server.replace(/^\[/, '').replace(/\]$/, ''),
    port: portOf(proxy, 443),
    id: uuid,
    aid: Number(proxy.alterId ?? 0),
    scy: str(proxy.cipher) ?? 'auto',
    type: 'none',
    tls: proxy.tls ? 'tls' : '',
  }

  switch (proxy.network) {
    case 'ws': {
      const opts = proxy['ws-opts'] ?? {}
      payload.net = opts['v2ray-http-upgrade'] ? 'httpupgrade' : 'ws'
      payload.host = firstString(opts.headers?.Host)
      payload.path = str(opts.path)
      break
    }
    case 'http': {
      const opts = proxy['http-opts'] ?? {}
      payload.net = 'http'
      payload.host = firstString(opts.headers?.Host)
      payload.path = firstString(opts.path)
      break
    }
    case 'h2': {
      const opts = proxy['h2-opts'] ?? {}
      payload.net = 'h2'
      payload.host = str(opts.host)
      payload.path = str(opts.path)
      break
    }
    case 'grpc':
      payload.net = 'grpc'
      payload.path = str(proxy['grpc-opts']?.['grpc-service-name'])
      break
    case 'tcp':
      payload.net = 'tcp'
      break
    default:
      break
  }

  payload.sni = str(proxy.servername)
  payload.fp = str(proxy['client-fingerprint'])
  payload.fingerprint = str(proxy.fingerprint)
  payload.alpn = Array.isArray(proxy.alpn) ? proxy.alpn.join(',') : undefined
  payload.allowInsecure = proxy['skip-cert-verify'] ? true : undefined

  return `vmess://${base64Encode(JSON.stringify(payload))}`
}

const serializeVless = (proxy: RawProxy): string => {
  const uuid = str(proxy.uuid)
  if (!uuid) throw new Error('VLESS 节点缺少 uuid')

  const pairs: QueryPair[] = []
  const reality = proxy['reality-opts']
  if (reality) {
    pairs.push(['security', 'reality'])
    pairs.push(['pbk', str(reality['public-key'])])
    pairs.push(['sid', str(reality['short-id'])])
  } else if (proxy.tls) {
    pairs.push(['security', 'tls'])
  }
  pairs.push(['flow', str(proxy.flow)])
  pairs.push(['sni', str(proxy.servername)])
  pairs.push(['alpn', proxy.alpn])
  pairs.push(['skip-cert-verify', proxy['skip-cert-verify']])
  pairs.push(['fp', str(proxy['client-fingerprint'])])
  pairs.push(['fingerprint', str(proxy.fingerprint)])

  switch (proxy.network) {
    case 'ws': {
      const opts = proxy['ws-opts'] ?? {}
      pairs.push(['type', opts['v2ray-http-upgrade'] ? 'httpupgrade' : 'ws'])
      pairs.push(['host', firstString(opts.headers?.Host)])
      pairs.push(['path', str(opts.path)])
      break
    }
    case 'http': {
      const opts = proxy['http-opts'] ?? {}
      pairs.push(['type', 'http'])
      pairs.push(['host', firstString(opts.headers?.Host)])
      pairs.push(['path', firstString(opts.path)])
      break
    }
    case 'h2': {
      const opts = proxy['h2-opts'] ?? {}
      pairs.push(['type', 'h2'])
      pairs.push(['host', str(opts.host)])
      pairs.push(['path', str(opts.path)])
      break
    }
    case 'grpc':
      pairs.push(['type', 'grpc'])
      pairs.push([
        'service-name',
        str(proxy['grpc-opts']?.['grpc-service-name']),
      ])
      break
    case 'tcp':
      pairs.push(['type', 'tcp'])
      break
    default:
      break
  }

  return buildUri(
    'vless',
    proxy,
    443,
    encodeURIComponent(uuid),
    pairs,
    proxy.name,
  )
}

const serializeTrojan = (proxy: RawProxy): string => {
  const password = str(proxy.password)
  if (!password) throw new Error('Trojan 节点缺少 password')

  const pairs: QueryPair[] = []
  const reality = proxy['reality-opts']
  if (reality) {
    pairs.push(['security', 'reality'])
    pairs.push(['pbk', str(reality['public-key'])])
    pairs.push(['sid', str(reality['short-id'])])
  } else if (proxy.tls) {
    pairs.push(['security', 'tls'])
  }
  pairs.push(...commonTlsPairs(proxy))
  pairs.push(...transportForTrojanLike(proxy))

  const ssOpts = proxy['ss-opts']
  if (ssOpts?.enabled && str(ssOpts.method) && str(ssOpts.password)) {
    pairs.push(['encryption', `ss;${ssOpts.method};${ssOpts.password}`])
  }

  return buildUri(
    'trojan',
    proxy,
    443,
    encodeURIComponent(password),
    pairs,
    proxy.name,
  )
}

const serializeAnyTls = (proxy: RawProxy): string => {
  const pairs: QueryPair[] = [
    ['sni', str(proxy.sni)],
    ['alpn', proxy.alpn],
    ['fp', str(proxy['client-fingerprint'])],
    ['fingerprint', str(proxy.fingerprint)],
    ['skip-cert-verify', proxy['skip-cert-verify']],
    ['udp', proxy.udp],
    ['idle-session-check-interval', proxy['idle-session-check-interval']],
    ['idle-session-timeout', proxy['idle-session-timeout']],
    ['min-idle-session', proxy['min-idle-session']],
  ]

  return buildUri(
    'anytls',
    proxy,
    443,
    str(proxy.password) ? encodeURIComponent(str(proxy.password)!) : '',
    pairs,
    proxy.name,
  )
}

const serializeHysteria2 = (proxy: RawProxy): string => {
  const password = str(proxy.password)
  if (!password) throw new Error('Hysteria2 节点缺少 password')

  const pairs: QueryPair[] = [
    ['sni', str(proxy.sni)],
    ['mport', str(proxy.ports)],
    ['obfs', str(proxy.obfs)],
    ['obfs-password', str(proxy['obfs-password'])],
    ['insecure', proxy['skip-cert-verify']],
    ['fastopen', proxy.tfo],
    ['pinSHA256', str(proxy.fingerprint)],
    ['alpn', proxy.alpn],
  ]

  return buildUri(
    'hysteria2',
    proxy,
    443,
    encodeURIComponent(password),
    pairs,
    proxy.name,
  )
}

const serializeHysteria = (proxy: RawProxy): string => {
  const pairs: QueryPair[] = [
    ['auth', str(proxy['auth-str']) ?? str(proxy.auth)],
    ['mport', str(proxy.ports)],
    ['protocol', str(proxy.protocol)],
    ['obfs', str(proxy.obfs)],
    ['obfsParam', str(proxy['obfs-protocol'])],
    ['upmbps', str(proxy.up)],
    ['downmbps', str(proxy.down)],
    ['insecure', proxy['skip-cert-verify']],
    ['fast-open', proxy['fast-open']],
    ['sni', str(proxy.sni)],
    ['peer', str(proxy.sni)],
    ['alpn', proxy.alpn],
    ['fingerprint', str(proxy.fingerprint)],
    ['recv-window-conn', proxy['recv-window-conn']],
    ['recv-window', proxy['recv-window']],
    ['ca', str(proxy.ca)],
    ['ca-str', str(proxy['ca-str'])],
    ['disable-mtu-discovery', proxy['disable-mtu-discovery']],
  ]

  return buildUri('hysteria', proxy, 443, '', pairs, proxy.name)
}

const serializeTuic = (proxy: RawProxy): string => {
  const uuid = str(proxy.uuid)
  if (!uuid) throw new Error('TUIC 节点缺少 uuid')

  const pairs: QueryPair[] = [
    ['token', str(proxy.token)],
    ['ip', str(proxy.ip)],
    ['heartbeat-interval', proxy['heartbeat-interval']],
    ['alpn', proxy.alpn],
    ['disable-sni', proxy['disable-sni']],
    ['reduce-rtt', proxy['reduce-rtt']],
    ['request-timeout', proxy['request-timeout']],
    ['udp-relay-mode', str(proxy['udp-relay-mode'])],
    ['congestion-controller', str(proxy['congestion-controller'])],
    ['max-udp-relay-packet-size', proxy['max-udp-relay-packet-size']],
    ['fast-open', proxy['fast-open']],
    ['skip-cert-verify', proxy['skip-cert-verify']],
    ['max-open-streams', proxy['max-open-streams']],
    ['sni', str(proxy.sni)],
  ]

  const auth = `${encodeURIComponent(uuid)}:${encodeURIComponent(str(proxy.password) ?? '')}`
  return buildUri('tuic', proxy, 443, auth, pairs, proxy.name)
}

const serializeWireguard = (proxy: RawProxy): string => {
  const privateKey = str(proxy['private-key'])
  if (!privateKey) throw new Error('WireGuard 节点缺少 private-key')

  const peer = Array.isArray(proxy.peers) ? (proxy.peers[0] ?? {}) : {}
  const address = [str(proxy.ip), str(proxy.ipv6)].filter(Boolean).join(',')
  const pairs: QueryPair[] = [
    ['address', address],
    ['publickey', str(proxy['public-key']) ?? str(peer['public-key'])],
    ['allowed-ips', proxy['allowed-ips'] ?? peer['allowed-ips']],
    [
      'pre-shared-key',
      str(proxy['pre-shared-key']) ?? str(peer['pre-shared-key']),
    ],
    ['reserved', proxy.reserved ?? peer.reserved],
    ['udp', proxy.udp ?? true],
    ['mtu', proxy.mtu],
    ['dialer-proxy', str(proxy['dialer-proxy'])],
    ['remote-dns-resolve', proxy['remote-dns-resolve']],
    ['dns', proxy.dns],
  ]

  return buildUri(
    'wireguard',
    proxy,
    443,
    encodeURIComponent(privateKey),
    pairs,
    proxy.name,
  )
}

const serializeHttpOrSocks = (proxy: RawProxy): string => {
  const isSocks = proxy.type === 'socks5'
  const scheme = isSocks ? 'socks5' : proxy.tls ? 'https' : 'http'
  const pairs: QueryPair[] = [
    ['fingerprint', str(proxy.fingerprint)],
    ['skip-cert-verify', proxy['skip-cert-verify']],
    ['ip-version', str(proxy['ip-version'])],
  ]
  if (isSocks) pairs.push(['udp', proxy.udp])

  return buildUri(
    scheme,
    proxy,
    isSocks ? 1080 : proxy.tls ? 443 : 80,
    encodeBasicAuth(proxy.username, proxy.password),
    pairs,
    proxy.name,
  )
}

/** 把单个 Clash 节点配置转换为分享链接。没有通用分享格式的协议返回 null。 */
export function proxyToShareUri(proxy: IProxyConfig | RawProxy): string | null {
  try {
    const p = proxy as RawProxy
    switch (p.type) {
      case 'ss':
        return serializeSs(p)
      case 'ssr':
        return serializeSsr(p)
      case 'vmess':
        return serializeVmess(p)
      case 'vless':
        return serializeVless(p)
      case 'trojan':
        return serializeTrojan(p)
      case 'anytls':
        return serializeAnyTls(p)
      case 'hysteria2':
        return serializeHysteria2(p)
      case 'hysteria':
        return serializeHysteria(p)
      case 'tuic':
        return serializeTuic(p)
      case 'wireguard':
        return serializeWireguard(p)
      case 'http':
      case 'socks5':
        return serializeHttpOrSocks(p)
      default:
        return null
    }
  } catch {
    return null
  }
}

/** 批量转换为换行分隔的分享链接文本，并统计无法转换的节点数。 */
export function proxiesToShareText(proxies: Array<IProxyConfig | RawProxy>): {
  text: string
  exported: number
  skipped: number
} {
  const lines: string[] = []
  for (const proxy of proxies) {
    const uri = proxyToShareUri(proxy)
    if (uri) lines.push(uri)
  }
  return {
    text: lines.join('\n'),
    exported: lines.length,
    skipped: proxies.length - lines.length,
  }
}
