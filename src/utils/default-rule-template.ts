import yaml from 'js-yaml'

const BUILTIN_RULESET_BASE_PATH = './ruleset/builtin/loyalsoldier'
const LOYALSOLDIER_RULESET_BASE_URL =
  'https://gcore.jsdelivr.net/gh/Loyalsoldier/clash-rules@release'

// 内置 DNS 兜底配置，与 DNS 覆写（dns_config.yaml）的 dns 段保持一致。
// 无规则 local / remote 订阅套用默认规则模板时一并注入，使这类订阅
// 在「DNS 覆写」开关未打开时也有一份完整、可控的 DNS 配置。
// 注意：订阅自带 dns 时模板合并不覆盖；DNS 覆写开关打开时会强制覆盖本配置。
const BUILTIN_DNS_CONFIG = `dns:
  enable: true
  listen: :53
  enhanced-mode: fake-ip
  fake-ip-range: 198.18.0.1/16
  fake-ip-filter-mode: blacklist
  prefer-h3: false
  respect-rules: false
  use-hosts: false
  use-system-hosts: false
  fake-ip-filter:
  - '*.lan'
  - '*.local'
  - '*.arpa'
  - time.*.com
  - ntp.*.com
  - time.*.com
  - +.market.xiaomi.com
  - localhost.ptlogin2.qq.com
  - '*.msftncsi.com'
  - www.msftconnecttest.com
  default-nameserver:
  - system
  - 223.6.6.6
  - 8.8.8.8
  - 2400:3200::1
  - 2001:4860:4860::8888
  nameserver:
  - 8.8.8.8
  - https://doh.pub/dns-query
  - https://dns.alidns.com/dns-query
  fallback: []
  nameserver-policy: {}
  proxy-server-nameserver:
  - https://doh.pub/dns-query
  - https://dns.alidns.com/dns-query
  - tls://223.5.5.5
  direct-nameserver: []
  direct-nameserver-follow-policy: false
  fallback-filter:
    geoip: true
    geoip-code: CN
    ipcidr:
    - 240.0.0.0/4
    - 0.0.0.0/32
    domain:
    - +.google.com
    - +.facebook.com
    - +.youtube.com`

const PRIVATE_DIRECT_RULE_LINES = [
  'GEOSITE,private,全球直连',
  'DOMAIN-SUFFIX,local,全球直连',
  'DOMAIN-SUFFIX,lan,全球直连',
  'IP-CIDR,0.0.0.0/8,全球直连,no-resolve',
  'IP-CIDR,10.0.0.0/8,全球直连,no-resolve',
  'IP-CIDR,100.64.0.0/10,全球直连,no-resolve',
  'IP-CIDR,127.0.0.0/8,全球直连,no-resolve',
  'IP-CIDR,169.254.0.0/16,全球直连,no-resolve',
  'IP-CIDR,172.16.0.0/12,全球直连,no-resolve',
  'IP-CIDR,192.168.0.0/16,全球直连,no-resolve',
  'IP-CIDR,224.0.0.0/4,全球直连,no-resolve',
  'IP-CIDR6,::1/128,全球直连,no-resolve',
  'IP-CIDR6,fc00::/7,全球直连,no-resolve',
  'IP-CIDR6,fe80::/10,全球直连,no-resolve',
]

const PRIVATE_DIRECT_RULES = PRIVATE_DIRECT_RULE_LINES.map(
  (rule) => `  - ${rule}`,
).join('\n')

const BUILTIN_RULE_SET_RULE_LINES = [
  'RULE-SET,Reject,全球拦截',
  'RULE-SET,Direct,全球直连',
  'RULE-SET,Proxy,节点选择',
]

const STANDARD_RULE_PROVIDERS = `rule-providers:
  Reject:
    type: http
    behavior: domain
    format: yaml
    url: ${LOYALSOLDIER_RULESET_BASE_URL}/reject.txt
    path: ${BUILTIN_RULESET_BASE_PATH}/reject.yaml
    interval: 86400
  Direct:
    type: http
    behavior: domain
    format: yaml
    url: ${LOYALSOLDIER_RULESET_BASE_URL}/direct.txt
    path: ${BUILTIN_RULESET_BASE_PATH}/direct.yaml
    interval: 86400
  Proxy:
    type: http
    behavior: domain
    format: yaml
    url: ${LOYALSOLDIER_RULESET_BASE_URL}/proxy.txt
    path: ${BUILTIN_RULESET_BASE_PATH}/proxy.yaml
    interval: 86400`

export const UNIVERSAL_RECOMMENDED_RULE_TEMPLATE = `${BUILTIN_DNS_CONFIG}

proxy-groups:
  - name: 节点选择
    type: select
    proxies:
      - 自动选择
      - 故障转移
      - __ALL_PROXIES__
    use:
      - __ALL_PROXY_PROVIDERS__
  - name: 自动选择
    type: url-test
    proxies:
      - __ALL_PROXIES__
    use:
      - __ALL_PROXY_PROVIDERS__
    url: https://www.gstatic.com/generate_204
    interval: 300
    tolerance: 50
    timeout: 5000
    lazy: false
  - name: 故障转移
    type: fallback
    proxies:
      - __ALL_PROXIES__
    use:
      - __ALL_PROXY_PROVIDERS__
    url: https://www.gstatic.com/generate_204
    interval: 300
    timeout: 5000
    lazy: false
  - name: 全球直连
    type: select
    proxies:
      - DIRECT
  - name: 全球拦截
    type: select
    proxies:
      - REJECT
${STANDARD_RULE_PROVIDERS}
rules:
${PRIVATE_DIRECT_RULES}
  - RULE-SET,Reject,全球拦截
  - GEOSITE,category-ads-all,全球拦截
  - RULE-SET,Direct,全球直连
  - GEOSITE,apple,节点选择
  - GEOSITE,microsoft,节点选择
  - GEOSITE,google,节点选择
  - GEOSITE,telegram,节点选择
  - GEOSITE,geolocation-!cn,节点选择
  - GEOSITE,cn,全球直连
  - GEOIP,CN,全球直连,no-resolve
  - RULE-SET,Proxy,节点选择
  - MATCH,节点选择
`

const STANDARD_SPLIT_RULES = `rules:
${PRIVATE_DIRECT_RULES}
  - RULE-SET,Reject,全球拦截
  - RULE-SET,Direct,全球直连
  - GEOIP,CN,全球直连,no-resolve
  - RULE-SET,Proxy,节点选择
  - MATCH,节点选择`

const STANDARD_DIRECT_REJECT_GROUPS = `  - name: 全球直连
    type: select
    proxies:
      - DIRECT
  - name: 全球拦截
    type: select
    proxies:
      - REJECT`

export const STANDARD_MANUAL_RULE_TEMPLATE = `${BUILTIN_DNS_CONFIG}

proxy-groups:
  - name: 节点选择
    type: select
    proxies:
      - __ALL_PROXIES__
    use:
      - __ALL_PROXY_PROVIDERS__
${STANDARD_DIRECT_REJECT_GROUPS}
${STANDARD_RULE_PROVIDERS}
${STANDARD_SPLIT_RULES}
`

export const STANDARD_MANUAL_AUTO_RULE_TEMPLATE = `${BUILTIN_DNS_CONFIG}

proxy-groups:
  - name: 自动选择
    type: url-test
    proxies:
      - __ALL_PROXIES__
    use:
      - __ALL_PROXY_PROVIDERS__
    url: https://www.gstatic.com/generate_204
    interval: 300
    tolerance: 50
    timeout: 5000
    lazy: false
  - name: 节点选择
    type: select
    proxies:
      - 自动选择
      - __ALL_PROXIES__
    use:
      - __ALL_PROXY_PROVIDERS__
${STANDARD_DIRECT_REJECT_GROUPS}
${STANDARD_RULE_PROVIDERS}
${STANDARD_SPLIT_RULES}
`

export const STANDARD_AUTO_RULE_TEMPLATE = `${BUILTIN_DNS_CONFIG}

proxy-groups:
  - name: 节点选择
    type: url-test
    proxies:
      - __ALL_PROXIES__
    use:
      - __ALL_PROXY_PROVIDERS__
    url: https://www.gstatic.com/generate_204
    interval: 300
    tolerance: 50
    timeout: 5000
    lazy: false
${STANDARD_DIRECT_REJECT_GROUPS}
${STANDARD_RULE_PROVIDERS}
${STANDARD_SPLIT_RULES}
`

export const STANDARD_FALLBACK_RULE_TEMPLATE = `${BUILTIN_DNS_CONFIG}

proxy-groups:
  - name: 节点选择
    type: fallback
    proxies:
      - __ALL_PROXIES__
    use:
      - __ALL_PROXY_PROVIDERS__
    url: https://www.gstatic.com/generate_204
    interval: 300
    timeout: 5000
    lazy: false
${STANDARD_DIRECT_REJECT_GROUPS}
${STANDARD_RULE_PROVIDERS}
${STANDARD_SPLIT_RULES}
`

export const STANDARD_LOAD_BALANCE_RULE_TEMPLATE = `${BUILTIN_DNS_CONFIG}

proxy-groups:
  - name: 节点选择
    type: load-balance
    proxies:
      - __ALL_PROXIES__
    use:
      - __ALL_PROXY_PROVIDERS__
    url: https://www.gstatic.com/generate_204
    interval: 300
    timeout: 5000
    strategy: consistent-hashing
    lazy: false
${STANDARD_DIRECT_REJECT_GROUPS}
${STANDARD_RULE_PROVIDERS}
${STANDARD_SPLIT_RULES}
`

// ===== 精选规则模板1：取自正式版「会议」订阅的 DNS 与规则体系 =====
// DNS 为会议订阅实际生效的全局 DNS 覆写配置；规则集（ACL4SSR）与代理组、
// 规则列表忠实还原自会议订阅，地区节点组使用 include-all + filter 自动归类，
// 可通用于任意订阅。
const FEATURED_1_DNS_CONFIG = `dns:
  enable: true
  listen: :53
  enhanced-mode: fake-ip
  fake-ip-range: 198.18.0.1/16
  fake-ip-filter-mode: blacklist
  prefer-h3: false
  respect-rules: false
  use-hosts: false
  use-system-hosts: false
  fake-ip-filter:
  - '*.lan'
  - '*.local'
  - '*.arpa'
  - time.*.com
  - ntp.*.com
  - time.*.com
  - +.market.xiaomi.com
  - localhost.ptlogin2.qq.com
  - '*.msftncsi.com'
  - www.msftconnecttest.com
  default-nameserver:
  - system
  - 223.6.6.6
  - 8.8.8.8
  - 2400:3200::1
  - 2001:4860:4860::8888
  nameserver:
  - 8.8.8.8
  - https://doh.pub/dns-query
  - https://dns.alidns.com/dns-query
  fallback: []
  nameserver-policy: {}
  proxy-server-nameserver:
  - https://doh.pub/dns-query
  - https://dns.alidns.com/dns-query
  - tls://223.5.5.5
  direct-nameserver: []
  direct-nameserver-follow-policy: false
  fallback-filter:
    geoip: true
    geoip-code: CN
    ipcidr:
    - 240.0.0.0/4
    - 0.0.0.0/32
    domain:
    - +.google.com
    - +.facebook.com
    - +.youtube.com`

const FEATURED_1_RULE_PROVIDERS = `rule-providers:
  LocalAreaNetwork:
    url: https://testingcf.jsdelivr.net/gh/ACL4SSR/ACL4SSR@master/Clash/LocalAreaNetwork.list
    path: ./ruleset/LocalAreaNetwork.list
    behavior: classical
    interval: 86400
    format: text
    type: http
  UnBan:
    url: https://testingcf.jsdelivr.net/gh/ACL4SSR/ACL4SSR@master/Clash/UnBan.list
    path: ./ruleset/UnBan.list
    behavior: classical
    interval: 86400
    format: text
    type: http
  BanAD:
    url: https://testingcf.jsdelivr.net/gh/ACL4SSR/ACL4SSR@master/Clash/BanAD.list
    path: ./ruleset/BanAD.list
    behavior: classical
    interval: 86400
    format: text
    type: http
  BanProgramAD:
    url: https://testingcf.jsdelivr.net/gh/ACL4SSR/ACL4SSR@master/Clash/BanProgramAD.list
    path: ./ruleset/BanProgramAD.list
    behavior: classical
    interval: 86400
    format: text
    type: http
  GoogleFCM:
    url: https://testingcf.jsdelivr.net/gh/ACL4SSR/ACL4SSR@master/Clash/Ruleset/GoogleFCM.list
    path: ./ruleset/GoogleFCM.list
    behavior: classical
    interval: 86400
    format: text
    type: http
  GoogleCN:
    url: https://testingcf.jsdelivr.net/gh/ACL4SSR/ACL4SSR@master/Clash/GoogleCN.list
    path: ./ruleset/GoogleCN.list
    behavior: classical
    interval: 86400
    format: text
    type: http
  SteamCN:
    url: https://testingcf.jsdelivr.net/gh/ACL4SSR/ACL4SSR@master/Clash/Ruleset/SteamCN.list
    path: ./ruleset/SteamCN.list
    behavior: classical
    interval: 86400
    format: text
    type: http
  Bing:
    url: https://testingcf.jsdelivr.net/gh/ACL4SSR/ACL4SSR@master/Clash/Bing.list
    path: ./ruleset/Bing.list
    behavior: classical
    interval: 86400
    format: text
    type: http
  OneDrive:
    url: https://testingcf.jsdelivr.net/gh/ACL4SSR/ACL4SSR@master/Clash/OneDrive.list
    path: ./ruleset/OneDrive.list
    behavior: classical
    interval: 86400
    format: text
    type: http
  Microsoft:
    url: https://testingcf.jsdelivr.net/gh/ACL4SSR/ACL4SSR@master/Clash/Microsoft.list
    path: ./ruleset/Microsoft.list
    behavior: classical
    interval: 86400
    format: text
    type: http
  Apple:
    url: https://testingcf.jsdelivr.net/gh/ACL4SSR/ACL4SSR@master/Clash/Apple.list
    path: ./ruleset/Apple.list
    behavior: classical
    interval: 86400
    format: text
    type: http
  Telegram:
    url: https://testingcf.jsdelivr.net/gh/ACL4SSR/ACL4SSR@master/Clash/Telegram.list
    path: ./ruleset/Telegram.list
    behavior: classical
    interval: 86400
    format: text
    type: http
  AI:
    url: https://testingcf.jsdelivr.net/gh/ACL4SSR/ACL4SSR@master/Clash/Ruleset/AI.list
    path: ./ruleset/AI.list
    behavior: classical
    interval: 86400
    format: text
    type: http
  OpenAi:
    url: https://testingcf.jsdelivr.net/gh/ACL4SSR/ACL4SSR@master/Clash/Ruleset/OpenAi.list
    path: ./ruleset/OpenAi.list
    behavior: classical
    interval: 86400
    format: text
    type: http
  NetEaseMusic:
    url: https://testingcf.jsdelivr.net/gh/ACL4SSR/ACL4SSR@master/Clash/Ruleset/NetEaseMusic.list
    path: ./ruleset/NetEaseMusic.list
    behavior: classical
    interval: 86400
    format: text
    type: http
  Epic:
    url: https://testingcf.jsdelivr.net/gh/ACL4SSR/ACL4SSR@master/Clash/Ruleset/Epic.list
    path: ./ruleset/Epic.list
    behavior: classical
    interval: 86400
    format: text
    type: http
  Origin:
    url: https://testingcf.jsdelivr.net/gh/ACL4SSR/ACL4SSR@master/Clash/Ruleset/Origin.list
    path: ./ruleset/Origin.list
    behavior: classical
    interval: 86400
    format: text
    type: http
  Sony:
    url: https://testingcf.jsdelivr.net/gh/ACL4SSR/ACL4SSR@master/Clash/Ruleset/Sony.list
    path: ./ruleset/Sony.list
    behavior: classical
    interval: 86400
    format: text
    type: http
  Steam:
    url: https://testingcf.jsdelivr.net/gh/ACL4SSR/ACL4SSR@master/Clash/Ruleset/Steam.list
    path: ./ruleset/Steam.list
    behavior: classical
    interval: 86400
    format: text
    type: http
  Nintendo:
    url: https://testingcf.jsdelivr.net/gh/ACL4SSR/ACL4SSR@master/Clash/Ruleset/Nintendo.list
    path: ./ruleset/Nintendo.list
    behavior: classical
    interval: 86400
    format: text
    type: http
  YouTube:
    url: https://testingcf.jsdelivr.net/gh/ACL4SSR/ACL4SSR@master/Clash/Ruleset/YouTube.list
    path: ./ruleset/YouTube.list
    behavior: classical
    interval: 86400
    format: text
    type: http
  Netflix:
    url: https://testingcf.jsdelivr.net/gh/ACL4SSR/ACL4SSR@master/Clash/Ruleset/Netflix.list
    path: ./ruleset/Netflix.list
    behavior: classical
    interval: 86400
    format: text
    type: http
  Bahamut:
    url: https://testingcf.jsdelivr.net/gh/ACL4SSR/ACL4SSR@master/Clash/Ruleset/Bahamut.list
    path: ./ruleset/Bahamut.list
    behavior: classical
    interval: 86400
    format: text
    type: http
  BilibiliHMT:
    url: https://testingcf.jsdelivr.net/gh/ACL4SSR/ACL4SSR@master/Clash/Ruleset/BilibiliHMT.list
    path: ./ruleset/BilibiliHMT.list
    behavior: classical
    interval: 86400
    format: text
    type: http
  Bilibili:
    url: https://testingcf.jsdelivr.net/gh/ACL4SSR/ACL4SSR@master/Clash/Ruleset/Bilibili.list
    path: ./ruleset/Bilibili.list
    behavior: classical
    interval: 86400
    format: text
    type: http
  ChinaMedia:
    url: https://testingcf.jsdelivr.net/gh/ACL4SSR/ACL4SSR@master/Clash/ChinaMedia.list
    path: ./ruleset/ChinaMedia.list
    behavior: classical
    interval: 86400
    format: text
    type: http
  ProxyMedia:
    url: https://testingcf.jsdelivr.net/gh/ACL4SSR/ACL4SSR@master/Clash/ProxyMedia.list
    path: ./ruleset/ProxyMedia.list
    behavior: classical
    interval: 86400
    format: text
    type: http
  ProxyGFWlist:
    url: https://testingcf.jsdelivr.net/gh/ACL4SSR/ACL4SSR@master/Clash/ProxyGFWlist.list
    path: ./ruleset/ProxyGFWlist.list
    behavior: classical
    interval: 86400
    format: text
    type: http
  ChinaDomain:
    url: https://testingcf.jsdelivr.net/gh/ACL4SSR/ACL4SSR@master/Clash/ChinaDomain.list
    path: ./ruleset/ChinaDomain.list
    behavior: classical
    interval: 86400
    format: text
    type: http
  ChinaCompanyIp:
    url: https://testingcf.jsdelivr.net/gh/ACL4SSR/ACL4SSR@master/Clash/ChinaCompanyIp.list
    path: ./ruleset/ChinaCompanyIp.list
    behavior: classical
    interval: 86400
    format: text
    type: http
  Download:
    url: https://testingcf.jsdelivr.net/gh/ACL4SSR/ACL4SSR@master/Clash/Download.list
    path: ./ruleset/Download.list
    behavior: classical
    interval: 86400
    format: text
    type: http`

const FEATURED_1_PROXY_GROUPS = `proxy-groups:
  - name: 🚀 节点选择
    type: select
    proxies:
    - ♻️ 自动选择
    - 🇭🇰 香港节点
    - 🇨🇳 台湾节点
    - 🇸🇬 狮城节点
    - 🇯🇵 日本节点
    - 🇺🇲 美国节点
    - 🇰🇷 韩国节点
    - 🚀 手动切换
    - DIRECT
  - name: 🚀 手动切换
    include-all: true
    type: select
  - name: ♻️ 自动选择
    type: url-test
    include-all: true
    interval: 300
    tolerance: 50
  - name: 📲 电报消息
    type: select
    proxies:
    - 🚀 节点选择
    - ♻️ 自动选择
    - 🇸🇬 狮城节点
    - 🇭🇰 香港节点
    - 🇨🇳 台湾节点
    - 🇯🇵 日本节点
    - 🇺🇲 美国节点
    - 🇰🇷 韩国节点
    - 🚀 手动切换
    - DIRECT
  - name: 💬 Ai平台
    type: select
    proxies:
    - 🚀 节点选择
    - ♻️ 自动选择
    - 🇸🇬 狮城节点
    - 🇭🇰 香港节点
    - 🇨🇳 台湾节点
    - 🇯🇵 日本节点
    - 🇺🇲 美国节点
    - 🇰🇷 韩国节点
    - 🚀 手动切换
    - DIRECT
  - name: 📹 油管视频
    type: select
    proxies:
    - 🚀 节点选择
    - ♻️ 自动选择
    - 🇸🇬 狮城节点
    - 🇭🇰 香港节点
    - 🇨🇳 台湾节点
    - 🇯🇵 日本节点
    - 🇺🇲 美国节点
    - 🇰🇷 韩国节点
    - 🚀 手动切换
    - DIRECT
  - name: 🎥 奈飞视频
    type: select
    proxies:
    - 🚀 节点选择
    - ♻️ 自动选择
    - 🎥 奈飞节点
    - 🇸🇬 狮城节点
    - 🇭🇰 香港节点
    - 🇨🇳 台湾节点
    - 🇯🇵 日本节点
    - 🇺🇲 美国节点
    - 🇰🇷 韩国节点
    - 🚀 手动切换
    - DIRECT
  - name: 📺 巴哈姆特
    type: select
    proxies:
    - 🇨🇳 台湾节点
    - 🚀 节点选择
    - 🚀 手动切换
    - DIRECT
  - name: 📺 哔哩哔哩
    type: select
    proxies:
    - 🎯 全球直连
    - 🇨🇳 台湾节点
    - 🇭🇰 香港节点
  - name: 🌍 国外媒体
    type: select
    proxies:
    - 🚀 节点选择
    - ♻️ 自动选择
    - 🇭🇰 香港节点
    - 🇨🇳 台湾节点
    - 🇸🇬 狮城节点
    - 🇯🇵 日本节点
    - 🇺🇲 美国节点
    - 🇰🇷 韩国节点
    - 🚀 手动切换
    - DIRECT
  - name: 🌏 国内媒体
    type: select
    proxies:
    - DIRECT
    - 🇭🇰 香港节点
    - 🇨🇳 台湾节点
    - 🇸🇬 狮城节点
    - 🇯🇵 日本节点
    - 🚀 手动切换
  - name: 📢 谷歌FCM
    type: select
    proxies:
    - DIRECT
    - 🚀 节点选择
    - 🇺🇲 美国节点
    - 🇭🇰 香港节点
    - 🇨🇳 台湾节点
    - 🇸🇬 狮城节点
    - 🇯🇵 日本节点
    - 🇰🇷 韩国节点
    - 🚀 手动切换
  - name: Ⓜ️ 微软Bing
    type: select
    proxies:
    - DIRECT
    - 🚀 节点选择
    - 🇺🇲 美国节点
    - 🇭🇰 香港节点
    - 🇨🇳 台湾节点
    - 🇸🇬 狮城节点
    - 🇯🇵 日本节点
    - 🇰🇷 韩国节点
    - 🚀 手动切换
  - name: Ⓜ️ 微软云盘
    type: select
    proxies:
    - DIRECT
    - 🚀 节点选择
    - 🇺🇲 美国节点
    - 🇭🇰 香港节点
    - 🇨🇳 台湾节点
    - 🇸🇬 狮城节点
    - 🇯🇵 日本节点
    - 🇰🇷 韩国节点
    - 🚀 手动切换
  - name: Ⓜ️ 微软服务
    type: select
    proxies:
    - 🚀 节点选择
    - DIRECT
    - 🇺🇲 美国节点
    - 🇭🇰 香港节点
    - 🇨🇳 台湾节点
    - 🇸🇬 狮城节点
    - 🇯🇵 日本节点
    - 🇰🇷 韩国节点
    - 🚀 手动切换
  - name: 🍎 苹果服务
    type: select
    proxies:
    - DIRECT
    - 🚀 节点选择
    - 🇺🇲 美国节点
    - 🇭🇰 香港节点
    - 🇨🇳 台湾节点
    - 🇸🇬 狮城节点
    - 🇯🇵 日本节点
    - 🇰🇷 韩国节点
    - 🚀 手动切换
  - name: 🎮 游戏平台
    type: select
    proxies:
    - DIRECT
    - 🚀 节点选择
    - 🇺🇲 美国节点
    - 🇭🇰 香港节点
    - 🇨🇳 台湾节点
    - 🇸🇬 狮城节点
    - 🇯🇵 日本节点
    - 🇰🇷 韩国节点
    - 🚀 手动切换
  - name: 🎶 网易音乐
    type: select
    include-all: true
    filter: (?i)网易|音乐|NetEase|Music
    proxies:
    - DIRECT
    - 🚀 节点选择
    - ♻️ 自动选择
  - name: 🎯 全球直连
    type: select
    proxies:
    - DIRECT
    - 🚀 节点选择
    - ♻️ 自动选择
  - name: 🛑 广告拦截
    type: select
    proxies:
    - REJECT
    - DIRECT
  - name: 🍃 应用净化
    type: select
    proxies:
    - REJECT
    - DIRECT
  - name: 🐟 漏网之鱼
    type: select
    proxies:
    - 🚀 节点选择
    - ♻️ 自动选择
    - DIRECT
    - 🇭🇰 香港节点
    - 🇨🇳 台湾节点
    - 🇸🇬 狮城节点
    - 🇯🇵 日本节点
    - 🇺🇲 美国节点
    - 🇰🇷 韩国节点
    - 🚀 手动切换
  - name: 🇭🇰 香港节点
    include-all: true
    filter: (?i)港|HK|hk|Hong Kong|HongKong|hongkong
    type: url-test
    interval: 300
    tolerance: 50
  - name: 🇯🇵 日本节点
    include-all: true
    filter: (?i)日本|川日|东京|大阪|泉日|埼玉|沪日|深日|JP|Japan
    type: url-test
    interval: 300
    tolerance: 50
  - name: 🇺🇲 美国节点
    include-all: true
    filter: (?i)美|波特兰|达拉斯|俄勒冈|凤凰城|费利蒙|硅谷|拉斯维加斯|洛杉矶|圣何塞|圣克拉拉|西雅图|芝加哥|US|United States
    type: url-test
    interval: 300
    tolerance: 50
  - name: 🇨🇳 台湾节点
    include-all: true
    filter: (?i)台|新北|彰化|TW|Taiwan
    type: url-test
    interval: 300
    tolerance: 50
  - name: 🇸🇬 狮城节点
    include-all: true
    filter: (?i)新加坡|坡|狮城|SG|Singapore
    type: url-test
    interval: 300
    tolerance: 50
  - name: 🇰🇷 韩国节点
    include-all: true
    filter: (?i)KR|Korea|KOR|首尔|韩|韓
    type: url-test
    interval: 300
    tolerance: 50
  - name: 🎥 奈飞节点
    include-all: true
    filter: (?i)NF|奈飞|解锁|Netflix|NETFLIX|Media
    type: select`

const FEATURED_1_RULES = `rules:
  - PROCESS-NAME,subs-check.exe,🎯 全球直连
  - PROCESS-NAME,subs-check,🎯 全球直连
  - RULE-SET,LocalAreaNetwork,🎯 全球直连
  - RULE-SET,UnBan,🎯 全球直连
  - RULE-SET,BanAD,🛑 广告拦截
  - RULE-SET,BanProgramAD,🍃 应用净化
  - RULE-SET,GoogleFCM,📢 谷歌FCM
  - RULE-SET,GoogleCN,🎯 全球直连
  - RULE-SET,SteamCN,🎯 全球直连
  - RULE-SET,Bing,Ⓜ️ 微软Bing
  - RULE-SET,OneDrive,Ⓜ️ 微软云盘
  - RULE-SET,Microsoft,Ⓜ️ 微软服务
  - RULE-SET,Apple,🍎 苹果服务
  - RULE-SET,Telegram,📲 电报消息
  - RULE-SET,AI,💬 Ai平台
  - RULE-SET,NetEaseMusic,🎶 网易音乐
  - RULE-SET,Epic,🎮 游戏平台
  - RULE-SET,Origin,🎮 游戏平台
  - RULE-SET,Sony,🎮 游戏平台
  - RULE-SET,Steam,🎮 游戏平台
  - RULE-SET,Nintendo,🎮 游戏平台
  - RULE-SET,YouTube,📹 油管视频
  - RULE-SET,Netflix,🎥 奈飞视频
  - RULE-SET,Bahamut,📺 巴哈姆特
  - RULE-SET,BilibiliHMT,📺 哔哩哔哩
  - RULE-SET,Bilibili,📺 哔哩哔哩
  - RULE-SET,ChinaMedia,🌏 国内媒体
  - RULE-SET,ProxyMedia,🌍 国外媒体
  - RULE-SET,ProxyGFWlist,🚀 节点选择
  - RULE-SET,ChinaDomain,🎯 全球直连
  - RULE-SET,ChinaCompanyIp,🎯 全球直连
  - RULE-SET,Download,🎯 全球直连
  - GEOIP,CN,🎯 全球直连
  - MATCH,🐟 漏网之鱼`

export const FEATURED_1_RULE_TEMPLATE = `${FEATURED_1_DNS_CONFIG}

${FEATURED_1_PROXY_GROUPS}
${FEATURED_1_RULE_PROVIDERS}
${FEATURED_1_RULES}
`

export interface RuleTemplatePreset {
  key: string
  label: string
  description: string
  template: string
}

export const SIMPLIFIED_RULE_TEMPLATE = `${BUILTIN_DNS_CONFIG}

proxy-groups:
  - name: 🚀 节点选择
    type: select
    proxies:
      - ♻️ 自动选择
      - 🚀 手动切换
      - __ALL_PROXIES__
    use:
      - __ALL_PROXY_PROVIDERS__
  - name: ♻️ 自动选择
    type: url-test
    proxies:
      - __ALL_PROXIES__
    use:
      - __ALL_PROXY_PROVIDERS__
    url: https://www.gstatic.com/generate_204
    interval: 300
    tolerance: 50
    timeout: 5000
    lazy: false
  - name: 🚀 手动切换
    type: select
    proxies:
      - __ALL_PROXIES__
    use:
      - __ALL_PROXY_PROVIDERS__
  - name: 🎯 全球直连
    type: select
    proxies:
      - DIRECT
  - name: 🛑 广告拦截
    type: select
    proxies:
      - REJECT
rule-providers:
  LocalAreaNetwork:
    url: https://testingcf.jsdelivr.net/gh/ACL4SSR/ACL4SSR@master/Clash/LocalAreaNetwork.list
    path: ./ruleset/LocalAreaNetwork.list
    behavior: classical
    interval: 86400
    format: text
    type: http
  UnBan:
    url: https://testingcf.jsdelivr.net/gh/ACL4SSR/ACL4SSR@master/Clash/UnBan.list
    path: ./ruleset/UnBan.list
    behavior: classical
    interval: 86400
    format: text
    type: http
  BanAD:
    url: https://testingcf.jsdelivr.net/gh/ACL4SSR/ACL4SSR@master/Clash/BanAD.list
    path: ./ruleset/BanAD.list
    behavior: classical
    interval: 86400
    format: text
    type: http
  GoogleCN:
    url: https://testingcf.jsdelivr.net/gh/ACL4SSR/ACL4SSR@master/Clash/GoogleCN.list
    path: ./ruleset/GoogleCN.list
    behavior: classical
    interval: 86400
    format: text
    type: http
  SteamCN:
    url: https://testingcf.jsdelivr.net/gh/ACL4SSR/ACL4SSR@master/Clash/Ruleset/SteamCN.list
    path: ./ruleset/SteamCN.list
    behavior: classical
    interval: 86400
    format: text
    type: http
  ProxyGFWlist:
    url: https://testingcf.jsdelivr.net/gh/ACL4SSR/ACL4SSR@master/Clash/ProxyGFWlist.list
    path: ./ruleset/ProxyGFWlist.list
    behavior: classical
    interval: 86400
    format: text
    type: http
  ChinaDomain:
    url: https://testingcf.jsdelivr.net/gh/ACL4SSR/ACL4SSR@master/Clash/ChinaDomain.list
    path: ./ruleset/ChinaDomain.list
    behavior: classical
    interval: 86400
    format: text
    type: http
  ChinaCompanyIp:
    url: https://testingcf.jsdelivr.net/gh/ACL4SSR/ACL4SSR@master/Clash/ChinaCompanyIp.list
    path: ./ruleset/ChinaCompanyIp.list
    behavior: classical
    interval: 86400
    format: text
    type: http
  Download:
    url: https://testingcf.jsdelivr.net/gh/ACL4SSR/ACL4SSR@master/Clash/Download.list
    path: ./ruleset/Download.list
    behavior: classical
    interval: 86400
    format: text
    type: http
rules:
  - PROCESS-NAME,subs-check.exe,🎯 全球直连
  - PROCESS-NAME,subs-check,🎯 全球直连
  - RULE-SET,LocalAreaNetwork,🎯 全球直连
  - RULE-SET,UnBan,🎯 全球直连
  - RULE-SET,BanAD,🛑 广告拦截
  - RULE-SET,GoogleCN,🎯 全球直连
  - RULE-SET,SteamCN,🎯 全球直连
  - RULE-SET,ProxyGFWlist,🚀 节点选择
  - RULE-SET,ChinaDomain,🎯 全球直连
  - RULE-SET,ChinaCompanyIp,🎯 全球直连
  - RULE-SET,Download,🎯 全球直连
  - GEOIP,CN,🎯 全球直连
  - MATCH,🚀 节点选择
`

// ===== 精准分类模板：会议分组结构 + 扩充的地区正则词表（更多城市名/ISO码/英文/emoji） =====
// 提升节点名地区归类命中率；仍依赖节点名包含地区关键字（这是上游 subconverter/ACL4SSR 的通用机制）。
export const PRECISE_RULE_TEMPLATE = `${FEATURED_1_DNS_CONFIG}

proxy-groups:
  - name: 🚀 节点选择
    type: select
    proxies:
    - ♻️ 自动选择
    - 🇭🇰 香港节点
    - 🇨🇳 台湾节点
    - 🇸🇬 狮城节点
    - 🇯🇵 日本节点
    - 🇺🇲 美国节点
    - 🇰🇷 韩国节点
    - 🚀 手动切换
    - DIRECT
  - name: 🚀 手动切换
    include-all: true
    type: select
  - name: ♻️ 自动选择
    type: url-test
    include-all: true
    interval: 300
    tolerance: 50
  - name: 📲 电报消息
    type: select
    proxies:
    - 🚀 节点选择
    - ♻️ 自动选择
    - 🇸🇬 狮城节点
    - 🇭🇰 香港节点
    - 🇨🇳 台湾节点
    - 🇯🇵 日本节点
    - 🇺🇲 美国节点
    - 🇰🇷 韩国节点
    - 🚀 手动切换
    - DIRECT
  - name: 💬 Ai平台
    type: select
    proxies:
    - 🚀 节点选择
    - ♻️ 自动选择
    - 🇸🇬 狮城节点
    - 🇭🇰 香港节点
    - 🇨🇳 台湾节点
    - 🇯🇵 日本节点
    - 🇺🇲 美国节点
    - 🇰🇷 韩国节点
    - 🚀 手动切换
    - DIRECT
  - name: 📹 油管视频
    type: select
    proxies:
    - 🚀 节点选择
    - ♻️ 自动选择
    - 🇸🇬 狮城节点
    - 🇭🇰 香港节点
    - 🇨🇳 台湾节点
    - 🇯🇵 日本节点
    - 🇺🇲 美国节点
    - 🇰🇷 韩国节点
    - 🚀 手动切换
    - DIRECT
  - name: 🎥 奈飞视频
    type: select
    proxies:
    - 🚀 节点选择
    - ♻️ 自动选择
    - 🎥 奈飞节点
    - 🇸🇬 狮城节点
    - 🇭🇰 香港节点
    - 🇨🇳 台湾节点
    - 🇯🇵 日本节点
    - 🇺🇲 美国节点
    - 🇰🇷 韩国节点
    - 🚀 手动切换
    - DIRECT
  - name: 📺 巴哈姆特
    type: select
    proxies:
    - 🇨🇳 台湾节点
    - 🚀 节点选择
    - 🚀 手动切换
    - DIRECT
  - name: 📺 哔哩哔哩
    type: select
    proxies:
    - 🎯 全球直连
    - 🇨🇳 台湾节点
    - 🇭🇰 香港节点
  - name: 🌍 国外媒体
    type: select
    proxies:
    - 🚀 节点选择
    - ♻️ 自动选择
    - 🇭🇰 香港节点
    - 🇨🇳 台湾节点
    - 🇸🇬 狮城节点
    - 🇯🇵 日本节点
    - 🇺🇲 美国节点
    - 🇰🇷 韩国节点
    - 🚀 手动切换
    - DIRECT
  - name: 🌏 国内媒体
    type: select
    proxies:
    - DIRECT
    - 🇭🇰 香港节点
    - 🇨🇳 台湾节点
    - 🇸🇬 狮城节点
    - 🇯🇵 日本节点
    - 🚀 手动切换
  - name: 📢 谷歌FCM
    type: select
    proxies:
    - DIRECT
    - 🚀 节点选择
    - 🇺🇲 美国节点
    - 🇭🇰 香港节点
    - 🇨🇳 台湾节点
    - 🇸🇬 狮城节点
    - 🇯🇵 日本节点
    - 🇰🇷 韩国节点
    - 🚀 手动切换
  - name: Ⓜ️ 微软Bing
    type: select
    proxies:
    - DIRECT
    - 🚀 节点选择
    - 🇺🇲 美国节点
    - 🇭🇰 香港节点
    - 🇨🇳 台湾节点
    - 🇸🇬 狮城节点
    - 🇯🇵 日本节点
    - 🇰🇷 韩国节点
    - 🚀 手动切换
  - name: Ⓜ️ 微软云盘
    type: select
    proxies:
    - DIRECT
    - 🚀 节点选择
    - 🇺🇲 美国节点
    - 🇭🇰 香港节点
    - 🇨🇳 台湾节点
    - 🇸🇬 狮城节点
    - 🇯🇵 日本节点
    - 🇰🇷 韩国节点
    - 🚀 手动切换
  - name: Ⓜ️ 微软服务
    type: select
    proxies:
    - 🚀 节点选择
    - DIRECT
    - 🇺🇲 美国节点
    - 🇭🇰 香港节点
    - 🇨🇳 台湾节点
    - 🇸🇬 狮城节点
    - 🇯🇵 日本节点
    - 🇰🇷 韩国节点
    - 🚀 手动切换
  - name: 🍎 苹果服务
    type: select
    proxies:
    - DIRECT
    - 🚀 节点选择
    - 🇺🇲 美国节点
    - 🇭🇰 香港节点
    - 🇨🇳 台湾节点
    - 🇸🇬 狮城节点
    - 🇯🇵 日本节点
    - 🇰🇷 韩国节点
    - 🚀 手动切换
  - name: 🎮 游戏平台
    type: select
    proxies:
    - DIRECT
    - 🚀 节点选择
    - 🇺🇲 美国节点
    - 🇭🇰 香港节点
    - 🇨🇳 台湾节点
    - 🇸🇬 狮城节点
    - 🇯🇵 日本节点
    - 🇰🇷 韩国节点
    - 🚀 手动切换
  - name: 🎶 网易音乐
    type: select
    include-all: true
    filter: (?i)网易|音乐|NetEase|Music
    proxies:
    - DIRECT
    - 🚀 节点选择
    - ♻️ 自动选择
  - name: 🎯 全球直连
    type: select
    proxies:
    - DIRECT
    - 🚀 节点选择
    - ♻️ 自动选择
  - name: 🛑 广告拦截
    type: select
    proxies:
    - REJECT
    - DIRECT
  - name: 🍃 应用净化
    type: select
    proxies:
    - REJECT
    - DIRECT
  - name: 🐟 漏网之鱼
    type: select
    proxies:
    - 🚀 节点选择
    - ♻️ 自动选择
    - DIRECT
    - 🇭🇰 香港节点
    - 🇨🇳 台湾节点
    - 🇸🇬 狮城节点
    - 🇯🇵 日本节点
    - 🇺🇲 美国节点
    - 🇰🇷 韩国节点
    - 🚀 手动切换
  - name: 🇭🇰 香港节点
    include-all: true
    filter: (?i)港|HK|Hong Kong|hongkong|HKG|香港|葵涌|大埔|沙田|屯门|元朗|九龙|新界|新界西|大屿山|赤鱲角|🇭🇰
    type: url-test
    interval: 300
    tolerance: 50
  - name: 🇯🇵 日本节点
    include-all: true
    filter: (?i)日|JP|Japan|日本|东京|大阪|京都|名古屋|札幌|福冈|横滨|川崎|神户|埼玉|千叶|川日|沪日|深日|成田|羽田|关西|🇯🇵
    type: url-test
    interval: 300
    tolerance: 50
  - name: 🇺🇲 美国节点
    include-all: true
    filter: (?i)美|US|USA|United States|America|美国|洛杉矶|圣何塞|硅谷|旧金山|三藩|费利蒙|弗里蒙特|圣克拉拉|拉斯维加斯|凤凰城|达拉斯|波特兰|俄勒冈|西雅图|芝加哥|纽约|亚特兰大|迈阿密|华盛顿|弗吉尼亚|新泽西|檀香山|夏威夷|USPS|UA|🇺🇸
    type: url-test
    interval: 300
    tolerance: 50
  - name: 🇨🇳 台湾节点
    include-all: true
    filter: (?i)台|TW|Taiwan|台湾|台北|新北|桃园|台中|台南|高雄|基隆|新竹|彰化|花莲|🇹🇼
    type: url-test
    interval: 300
    tolerance: 50
  - name: 🇸🇬 狮城节点
    include-all: true
    filter: (?i)新|SG|Singapore|新加坡|狮城|坡|裕廊|樟宜|🇸🇬
    type: url-test
    interval: 300
    tolerance: 50
  - name: 🇰🇷 韩国节点
    include-all: true
    filter: (?i)韩|韓|KR|KOR|Korea|韩国|首尔|釜山|仁川|大邱|光州|🇰🇷
    type: url-test
    interval: 300
    tolerance: 50
  - name: 🎥 奈飞节点
    include-all: true
    filter: (?i)NF|奈飞|解锁|Netflix|NETFLIX|Media
    type: select
${FEATURED_1_RULE_PROVIDERS}
${FEATURED_1_RULES}
`

export const RULE_TEMPLATE_PRESETS: RuleTemplatePreset[] = [
  {
    key: 'simplified',
    label: '简化模板',
    description:
      '仅保留核心分组与直连/拦截，不依赖节点名归类，节点名不规范也能用',
    template: SIMPLIFIED_RULE_TEMPLATE,
  },
  {
    key: 'precise-classification',
    label: '精准分类模板',
    description:
      '地区+应用细分：扩充地区正则词表提升归类命中率，含 ACL4SSR 应用规则集',
    template: PRECISE_RULE_TEMPLATE,
  },
  {
    key: 'featured-1',
    label: '精选规则模板1',
    description:
      '取自「会议」订阅的 DNS 与规则：ACL4SSR 规则集 + 分类代理组 + 地区自动选择',
    template: FEATURED_1_RULE_TEMPLATE,
  },
  {
    key: 'universal-recommended',
    label: '通用推荐模板',
    description: '推荐：GEOSITE / GEOIP + 内置规则集快照兜底，支持在线更新',
    template: UNIVERSAL_RECOMMENDED_RULE_TEMPLATE,
  },
  {
    key: 'standard-manual',
    label: '内置规则集 - 手动选择',
    description: '内置 Loyalsoldier 快照兜底，支持在线更新；节点由用户手动选择',
    template: STANDARD_MANUAL_RULE_TEMPLATE,
  },
  {
    key: 'standard-manual-auto',
    label: '内置规则集 - 手动 + 自动',
    description:
      '内置规则集快照兜底，支持在线更新；节点选择内可手动选节点或切到自动选择',
    template: STANDARD_MANUAL_AUTO_RULE_TEMPLATE,
  },
  {
    key: 'standard-auto',
    label: '内置规则集 - 自动测速',
    description:
      '内置规则集快照兜底，支持在线更新；命中节点选择后自动使用延迟最低节点',
    template: STANDARD_AUTO_RULE_TEMPLATE,
  },
  {
    key: 'standard-fallback',
    label: '内置规则集 - 故障转移',
    description:
      '内置规则集快照兜底，支持在线更新；命中节点选择后优先使用第一个可用节点',
    template: STANDARD_FALLBACK_RULE_TEMPLATE,
  },
  {
    key: 'standard-load-balance',
    label: '内置规则集 - 负载均衡',
    description:
      '内置规则集快照兜底，支持在线更新；命中节点选择后按一致性哈希分摊到多个节点',
    template: STANDARD_LOAD_BALANCE_RULE_TEMPLATE,
  },
]

const DEFAULT_RULE_TARGET = '节点选择'

const isRecord = (value: unknown): value is Record<string, any> =>
  Boolean(value) && typeof value === 'object' && !Array.isArray(value)

const getRuleText = (rule: unknown) =>
  typeof rule === 'string' ? rule.trim() : ''

const splitRule = (rule: unknown) =>
  getRuleText(rule)
    .split(',')
    .map((item) => item.trim())
    .filter(Boolean)

type RuleTarget = string

export interface RuleTemplateStrategyOption {
  name: string
  type: 'proxy-group'
  description: string
}

const STABLE_RULE_TARGETS: RuleTemplateStrategyOption[] = [
  {
    name: '节点选择',
    type: 'proxy-group',
    description: '代理：交给当前模板的主代理策略处理',
  },
  {
    name: '全球直连',
    type: 'proxy-group',
    description: '直连：不经过代理',
  },
  {
    name: '全球拦截',
    type: 'proxy-group',
    description: '拦截：拒绝连接',
  },
]

const STABLE_RULE_TARGET_NAMES = new Set(
  STABLE_RULE_TARGETS.map((target) => target.name),
)

const BUILTIN_LOYALSOLDIER_PROVIDER_PATHS: Record<string, string> = {
  reject: `${BUILTIN_RULESET_BASE_PATH}/reject.yaml`,
  direct: `${BUILTIN_RULESET_BASE_PATH}/direct.yaml`,
  proxy: `${BUILTIN_RULESET_BASE_PATH}/proxy.yaml`,
}

const BUILTIN_LOYALSOLDIER_PROVIDER_URLS: Record<string, string> = {
  reject: `${LOYALSOLDIER_RULESET_BASE_URL}/reject.txt`,
  direct: `${LOYALSOLDIER_RULESET_BASE_URL}/direct.txt`,
  proxy: `${LOYALSOLDIER_RULESET_BASE_URL}/proxy.txt`,
}

export const COMMON_RULE_TARGET_NAMES = STABLE_RULE_TARGETS.map(
  (target) => target.name,
)

export type TemplateRuleType =
  | 'DOMAIN'
  | 'DOMAIN-SUFFIX'
  | 'DOMAIN-KEYWORD'
  | 'DOMAIN-REGEX'
  | 'IP-CIDR'
  | 'IP-CIDR6'
  | 'GEOIP'
  | 'GEOSITE'
  | 'PROCESS-NAME'
  | 'PROCESS-PATH'
  | 'RULE-SET'

const getTemplateSource = (currentTemplate: string | undefined | null) =>
  currentTemplate?.trim()
    ? normalizeDefaultRuleTemplate(currentTemplate)
    : UNIVERSAL_RECOMMENDED_RULE_TEMPLATE

const parseDefaultRuleTemplate = (templateSource: string) => {
  const parsed = yaml.load(templateSource)

  if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) {
    throw new Error('默认规则模板必须是 YAML 对象')
  }

  return parsed as Record<string, any>
}

const getProxyGroupNames = (template: Record<string, any>) => {
  const groups = Array.isArray(template['proxy-groups'])
    ? template['proxy-groups']
    : []
  const names = new Set<string>()

  for (const group of groups) {
    if (!isRecord(group)) continue

    const name = typeof group.name === 'string' ? group.name.trim() : ''
    if (!name) continue
    names.add(name)
  }

  return names
}

const getProxyGroupOptions = (template: Record<string, any>) => {
  const groupNames = getProxyGroupNames(template)
  return STABLE_RULE_TARGETS.filter((target) => groupNames.has(target.name))
}

const hasProxyGroup = (template: Record<string, any>, name: string) =>
  STABLE_RULE_TARGET_NAMES.has(name) && getProxyGroupNames(template).has(name)

export const getDefaultRuleTemplateStrategyOptions = (
  currentTemplate: string | undefined | null,
) => {
  const templateSource = getTemplateSource(currentTemplate)
  const template = parseDefaultRuleTemplate(templateSource)
  return getProxyGroupOptions(template)
}

const hasTypedRule = (
  rules: unknown[],
  ruleType: TemplateRuleType,
  payload: string,
  target?: RuleTarget,
) =>
  rules.some((rule) => {
    const parts = splitRule(rule)

    return (
      parts[0]?.toUpperCase() === ruleType &&
      parts[1]?.toLowerCase() === payload.toLowerCase() &&
      (!target || parts[2] === target)
    )
  })

const normalizeRuleForCompare = (rule: unknown) =>
  getRuleText(rule)
    .split(',')
    .map((part) => part.trim())
    .filter(Boolean)
    .join(',')

const isSameRule = (left: unknown, right: unknown) =>
  normalizeRuleForCompare(left) === normalizeRuleForCompare(right)

const generateExtraRuleId = () =>
  globalThis.crypto?.randomUUID?.() ||
  `rule-extra-${Date.now()}-${Math.random().toString(36).slice(2, 8)}`

const getExtraRuleTargetIndex = (ruleType: string) => {
  switch (ruleType.trim().toUpperCase()) {
    case 'MATCH':
      return 1
    case 'IP-CIDR':
    case 'IP-CIDR6':
    case 'IP-ASN':
    case 'GEOIP':
    case 'GEOSITE':
    case 'DOMAIN':
    case 'DOMAIN-SUFFIX':
    case 'DOMAIN-KEYWORD':
    case 'DOMAIN-REGEX':
    case 'PROCESS-NAME':
    case 'PROCESS-PATH':
    case 'PROCESS-PATH-REGEX':
    case 'SRC-IP-CIDR':
    case 'DST-PORT':
    case 'SRC-PORT':
    case 'IN-PORT':
    case 'IN-TYPE':
    case 'IN-NAME':
    case 'NETWORK':
    case 'UID':
    case 'GID':
    case 'RULE-SET':
    case 'SCRIPT':
    case 'AND':
    case 'OR':
    case 'NOT':
      return 2
    default:
      return -1
  }
}

export const getDefaultRuleTemplateExtraRuleTarget = (rule: string) => {
  const parts = splitRule(rule)
  const ruleType = parts[0]
  if (!ruleType) return ''

  const targetIndex = getExtraRuleTargetIndex(ruleType)
  if (targetIndex < 0) return ''

  return parts[targetIndex] || ''
}

export const getDefaultRuleTemplateExtraRuleStatus = (
  currentTemplate: string | undefined | null,
  rule: string,
) => {
  const ruleText = getRuleText(rule)
  if (!ruleText) {
    return { valid: false, message: '规则为空' }
  }

  const target = getDefaultRuleTemplateExtraRuleTarget(ruleText)
  if (!target) {
    return { valid: false, message: '无法识别规则目标策略' }
  }

  if (!STABLE_RULE_TARGET_NAMES.has(target)) {
    return {
      valid: false,
      target,
      message: `补充规则只能引用通用策略：${COMMON_RULE_TARGET_NAMES.join(' / ')}`,
    }
  }

  try {
    const template = parseDefaultRuleTemplate(
      getTemplateSource(currentTemplate),
    )
    if (!hasProxyGroup(template, target)) {
      return {
        valid: false,
        target,
        message: `当前基础模板中不存在策略：${target}`,
      }
    }
  } catch (error) {
    return {
      valid: false,
      target,
      message: error instanceof Error ? error.message : '基础模板无效',
    }
  }

  return { valid: true, target, message: '有效' }
}

export const buildDefaultRuleTemplateExtraRuleText = (
  ruleType: TemplateRuleType,
  payload: string,
  target: RuleTarget = DEFAULT_RULE_TARGET,
) => {
  const value = payload.trim()
  const ruleTarget = target.trim() || DEFAULT_RULE_TARGET

  if (!value) {
    throw new Error('规则内容不能为空')
  }

  if (value.includes(',')) {
    throw new Error('规则内容不能包含英文逗号')
  }

  return `${ruleType},${value},${ruleTarget}`
}

export const createDefaultRuleTemplateExtraRule = (
  rule: string,
  source: IRuleTemplateExtraRule['source'] = 'manual',
): IRuleTemplateExtraRule => {
  const now = new Date().toISOString()

  return {
    id: generateExtraRuleId(),
    rule: rule.trim(),
    enabled: true,
    source,
    created_at: now,
    updated_at: now,
  }
}

export const addRuleToDefaultRuleTemplateExtraRules = (
  currentTemplate: string | undefined | null,
  currentExtraRules: IRuleTemplateExtraRule[] | undefined | null,
  ruleType: TemplateRuleType,
  payload: string,
  target?: RuleTarget,
  source: IRuleTemplateExtraRule['source'] = 'manual',
) => {
  const value = payload.trim()
  const ruleTarget = target?.trim() || DEFAULT_RULE_TARGET
  const templateSource = getTemplateSource(currentTemplate)
  const template = parseDefaultRuleTemplate(templateSource)
  const rules = Array.isArray(template.rules) ? [...template.rules] : []
  const rule = buildDefaultRuleTemplateExtraRuleText(
    ruleType,
    value,
    ruleTarget,
  )

  if (!STABLE_RULE_TARGET_NAMES.has(ruleTarget)) {
    throw new Error(
      `补充规则只能引用通用策略：${COMMON_RULE_TARGET_NAMES.join(' / ')}`,
    )
  }

  if (!hasProxyGroup(template, ruleTarget)) {
    throw new Error(`当前基础模板中不存在通用策略 ${ruleTarget}`)
  }

  if (hasTypedRule(rules, ruleType, value, ruleTarget)) {
    return {
      added: false,
      duplicateSource: 'template' as const,
      extraRules: currentExtraRules ?? [],
      rule,
      target: ruleTarget,
    }
  }

  const nextRules = [...(currentExtraRules ?? [])]
  const existingIndex = nextRules.findIndex((item) =>
    isSameRule(item.rule, rule),
  )
  if (existingIndex >= 0) {
    const existing = nextRules[existingIndex]
    if (existing.enabled === false) {
      nextRules[existingIndex] = {
        ...existing,
        enabled: true,
        updated_at: new Date().toISOString(),
      }

      return {
        added: true,
        reenabled: true,
        extraRules: nextRules,
        rule,
        target: ruleTarget,
      }
    }

    return {
      added: false,
      duplicateSource: 'extra' as const,
      extraRules: nextRules,
      rule,
      target: ruleTarget,
    }
  }

  nextRules.push(createDefaultRuleTemplateExtraRule(rule, source))

  return {
    added: true,
    extraRules: nextRules,
    rule,
    target: ruleTarget,
  }
}

export const addHostToDefaultRuleTemplateExtraRules = (
  currentTemplate: string | undefined | null,
  currentExtraRules: IRuleTemplateExtraRule[] | undefined | null,
  host: string,
  target: RuleTarget = DEFAULT_RULE_TARGET,
  source: IRuleTemplateExtraRule['source'] = 'manual',
) =>
  addRuleToDefaultRuleTemplateExtraRules(
    currentTemplate,
    currentExtraRules,
    'DOMAIN',
    host,
    target,
    source,
  )

const getBuiltinLoyalsoldierProviderName = (
  providerName: string,
  url: string,
  providerPath: string,
) =>
  Object.keys(BUILTIN_LOYALSOLDIER_PROVIDER_PATHS).find(
    (key) =>
      providerName === key ||
      url.endsWith(`/${key}.txt`) ||
      url.endsWith(`/${key}.yaml`) ||
      providerPath.endsWith(`/${key}.yaml`),
  )

const isBuiltinLoyalsoldierProvider = (url: string, providerPath: string) =>
  url.includes('loyalsoldier/clash-rules') ||
  providerPath.includes(BUILTIN_RULESET_BASE_PATH)

const createBuiltinLoyalsoldierRuleProvider = (name: string) => ({
  type: 'http',
  behavior: 'domain',
  format: 'yaml',
  url: BUILTIN_LOYALSOLDIER_PROVIDER_URLS[name],
  path: BUILTIN_LOYALSOLDIER_PROVIDER_PATHS[name],
  interval: 86400,
})

const shouldEnsureBuiltinRuleSets = (template: Record<string, any>) => {
  if (
    !hasProxyGroup(template, '节点选择') ||
    !hasProxyGroup(template, '全球直连') ||
    !hasProxyGroup(template, '全球拦截')
  ) {
    return false
  }

  const rules = Array.isArray(template.rules) ? template.rules : []
  const normalizedRules = new Set(rules.map(normalizeRuleForCompare))
  const hasUniversalMarkers =
    normalizedRules.has('GEOSITE,category-ads-all,全球拦截') &&
    normalizedRules.has('GEOSITE,geolocation-!cn,节点选择')

  const providers = isRecord(template['rule-providers'])
    ? template['rule-providers']
    : {}
  const hasBuiltinProvider = Object.entries(providers).some(
    ([name, provider]) => {
      if (!isRecord(provider)) return false

      const url = String(provider.url || '').toLowerCase()
      const providerPath = String(provider.path || '').toLowerCase()
      const providerName = name.toLowerCase()

      return Boolean(
        isBuiltinLoyalsoldierProvider(url, providerPath) &&
          getBuiltinLoyalsoldierProviderName(providerName, url, providerPath),
      )
    },
  )

  return hasUniversalMarkers || hasBuiltinProvider
}

const ensureBuiltinLoyalsoldierRuleProviders = (
  template: Record<string, any>,
) => {
  if (!isRecord(template['rule-providers'])) {
    template['rule-providers'] = {}
  }

  const providers = template['rule-providers'] as Record<string, any>

  ;(
    [
      ['Reject', 'reject'],
      ['Direct', 'direct'],
      ['Proxy', 'proxy'],
    ] as const
  ).forEach(([displayName, name]) => {
    if (!isRecord(providers[displayName])) {
      providers[displayName] = createBuiltinLoyalsoldierRuleProvider(name)
    }
  })
}

const findRuleIndex = (rules: unknown[], comparingRules: string[]) => {
  const comparingRuleSet = new Set(comparingRules.map(normalizeRuleForCompare))
  return rules.findIndex((rule) =>
    comparingRuleSet.has(normalizeRuleForCompare(rule)),
  )
}

const findMatchRuleIndex = (rules: unknown[]) =>
  rules.findIndex((rule) => splitRule(rule)[0]?.toUpperCase() === 'MATCH')

const insertMissingRuleBeforeAnchor = (
  rules: unknown[],
  rule: string,
  anchorRules: string[] = [],
) => {
  const ruleTexts = new Set(rules.map(normalizeRuleForCompare))
  if (ruleTexts.has(normalizeRuleForCompare(rule))) return false

  const anchorIndex = findRuleIndex(rules, anchorRules)
  const matchIndex = findMatchRuleIndex(rules)
  const insertIndex =
    anchorIndex >= 0 ? anchorIndex : matchIndex >= 0 ? matchIndex : rules.length
  rules.splice(insertIndex, 0, rule)
  return true
}

const insertMissingBuiltinRuleSetRules = (rules: unknown[]) => {
  let changed = false
  const [rejectRule, directRule, proxyRule] = BUILTIN_RULE_SET_RULE_LINES

  // 只有模板仍保留广告拦截意图（category-ads-all）时才补 Reject 规则集。
  // 用户把两条广告规则都删掉时视为主动关闭广告拦截，不再强行补回。
  const keepAdblock = rules.some(
    (rule) =>
      normalizeRuleForCompare(rule) === 'GEOSITE,category-ads-all,全球拦截',
  )
  if (keepAdblock) {
    changed =
      insertMissingRuleBeforeAnchor(rules, rejectRule, [
        'GEOSITE,category-ads-all,全球拦截',
      ]) || changed
  }
  changed =
    insertMissingRuleBeforeAnchor(rules, directRule, [
      'GEOSITE,apple,节点选择',
      'GEOSITE,microsoft,节点选择',
      'GEOSITE,google,节点选择',
      'GEOSITE,telegram,节点选择',
      'GEOSITE,geolocation-!cn,节点选择',
    ]) || changed
  changed = insertMissingRuleBeforeAnchor(rules, proxyRule) || changed

  return changed
}

export const dumpDefaultRuleTemplate = (template: Record<string, any>) =>
  yaml.dump(template, {
    lineWidth: -1,
    noRefs: true,
  })

export const normalizeDefaultRuleTemplate = (templateSource: string) => {
  try {
    const parsed = yaml.load(templateSource)
    if (!isRecord(parsed)) return templateSource

    let changed = false
    const groups = Array.isArray(parsed['proxy-groups'])
      ? parsed['proxy-groups']
      : []

    groups.forEach((group) => {
      if (!isRecord(group) || group.name !== DEFAULT_RULE_TARGET) return
      if (!Array.isArray(group.proxies)) return

      const nextProxies = group.proxies.filter((proxy) => proxy !== 'DIRECT')
      if (nextProxies.length !== group.proxies.length) {
        group.proxies = nextProxies
        changed = true
      }
    })

    const shouldEnsureBuiltinRuleSetsForTemplate =
      shouldEnsureBuiltinRuleSets(parsed)
    if (shouldEnsureBuiltinRuleSetsForTemplate) {
      ensureBuiltinLoyalsoldierRuleProviders(parsed)
      changed = true
    }

    const providers = isRecord(parsed['rule-providers'])
      ? parsed['rule-providers']
      : {}

    Object.entries(providers).forEach(([name, provider]) => {
      if (!isRecord(provider)) return

      const url = String(provider.url || '').toLowerCase()
      const providerPath = String(provider.path || '').toLowerCase()
      const format = String(provider.format || '').toLowerCase()
      const providerName = name.toLowerCase()
      const builtinProviderName = getBuiltinLoyalsoldierProviderName(
        providerName,
        url,
        providerPath,
      )

      if (
        isBuiltinLoyalsoldierProvider(url, providerPath) &&
        builtinProviderName
      ) {
        provider.type = 'http'
        provider.format = 'yaml'
        provider.url = BUILTIN_LOYALSOLDIER_PROVIDER_URLS[builtinProviderName]
        provider.path = BUILTIN_LOYALSOLDIER_PROVIDER_PATHS[builtinProviderName]
        provider.interval = 86400
        changed = true
        return
      }

      if (format === 'text' && url.includes('loyalsoldier/clash-rules')) {
        provider.format = 'yaml'
        changed = true
      }
    })

    const rules = Array.isArray(parsed.rules) ? parsed.rules : []
    const ruleTexts = new Set(rules.map(normalizeRuleForCompare))
    const hasDirectGroup = hasProxyGroup(parsed, '全球直连')
    const missingPrivateDirectRules = hasDirectGroup
      ? PRIVATE_DIRECT_RULE_LINES.filter(
          (rule) => !ruleTexts.has(normalizeRuleForCompare(rule)),
        )
      : []

    if (missingPrivateDirectRules.length > 0) {
      rules.unshift(...missingPrivateDirectRules)
      changed = true
    }

    if (shouldEnsureBuiltinRuleSetsForTemplate) {
      changed = insertMissingBuiltinRuleSetRules(rules) || changed
    }

    parsed.rules = rules.map((rule) => {
      const ruleText = getRuleText(rule)
      const parts = splitRule(ruleText)
      if (parts[0]?.toUpperCase() === 'GEOIP' && parts.length === 3) {
        changed = true
        return `${ruleText},no-resolve`
      }

      return rule
    })

    return changed ? dumpDefaultRuleTemplate(parsed) : templateSource
  } catch {
    return templateSource
  }
}
