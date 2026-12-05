# 二次开发变更整理

本文档用于整理 Clash Ultra 当前二次开发改动，方便后续继续开发、排查问题和交接。

## 1. 菜单与页面结构

### 左侧菜单

- 新增 `代理` 菜单页，路由为 `/ports`，用于承载新的代理模式管理。
- 原 `代理` 菜单显示名改为 `节点`，仍用于展示节点组和节点列表。
- `节点` 与 `订阅` 菜单位置已调整。
- `测试` 页面保留原解锁/可用性测试能力，并扩展为可选运行入口测试。

相关文件：

- `src/pages/_routers.tsx`
- `src/pages/_layout/hooks/use-nav-menu-order.ts`
- `src/locales/*/layout.json`
- `src/pages/ports.tsx`

## 2. 代理模式重构

### 三种代理模式

新的 `代理` 页中统一展示三种模式：

1. `系统代理`
   - 迁移原项目系统代理入口能力。
   - 使用原来的系统代理端口配置和开关逻辑。

2. `端口代理`
   - 新增能力。
   - 支持创建多个独立端口入口。
   - 每个端口代理可以单独开启/关闭。
   - 支持总开关批量开启/关闭已配置的端口代理。

3. `虚拟网卡代理`
   - 对应首页原 `虚拟网卡模式 / TUN`。
   - 使用原项目 TUN 开关逻辑。

### 互斥关系

- `系统代理`、`端口代理`、`虚拟网卡代理` 三者实际运行时互斥。
- 开启端口代理时，会关闭系统代理和 TUN。
- 开启系统代理或 TUN 时，会关闭端口代理。
- 页签切换只代表正在查看，不直接切换运行模式；只有开关动作才改变实际代理模式。

相关文件：

- `src/pages/ports.tsx`
- `src/components/home/proxy-tun-card.tsx`
- `src-tauri/src/config/app_config.rs`
- `src-tauri/src/feat/config.rs`

## 3. 端口代理功能

### 基本配置

每个端口代理支持：

- 名称
- 类型：`mixed` / `http` / `socks`
- 监听地址
- 端口
- UDP 开关（HTTP 类型除外）
- 路由策略：`规则` / `全局` / `直连`
- 绑定订阅
- 开启/关闭状态
- 独立链式代理配置
- 独立代理组选择状态

端口代理配置保存在 应用配置中：

```yaml
port_proxies:
  - id: ...
    name: ...
    type: mixed
    listen: 127.0.0.1
    port: 10001
    routeMode: rule
    enabled: true
    subscriptionUid: ...
    subscriptionName: ...
    nodeGroup: ...
    proxy: ...
    chain:
      enabled: false
      nodes: []
    selected:
      - name: 订阅名(端口代理名称) - 节点选择
        now: 订阅名 - 美国01
```

对应类型：

- `IVergePortProxy`
- `IVergePortProxyChain`

相关文件：

- `src-tauri/src/config/app_config.rs`
- `src/pages/ports.tsx`
- `src/types/global.d.ts`

### UI 行为

- 点击 `添加` 弹出新建端口代理对话框。
- 添加后立即保存，不再需要额外点击保存按钮。
- 每个端口代理以卡片/下拉栏展示。
- 卡片展示：名称、端口、类型、订阅、最近命中的节点组和节点、链式代理状态。
- 每个端口代理卡片内提供 `规则 / 全局 / 直连` 切换；该切换只影响当前端口。
- 新建/编辑端口代理对话框也可以设置默认路由策略。
- 展开卡片后展示节点组与节点，样式尽量与 `节点` 页面保持一致。
- 选中端口代理卡片后，再点击 `链式代理`，配置的是当前选中的端口代理链路。
- 端口代理已连接链式代理时，链式代理优先接管该端口流量，卡片内 `规则 / 全局 / 直连` 切换禁用，断开链式代理后恢复。

### 运行时生成

启用端口代理后，运行配置会生成 Mihomo `listeners`：

```yaml
listeners:
  - name: 示例端口代理
    type: mixed
    listen: 127.0.0.1
    port: 10001
    rule: port-proxy-xxx
```

核心逻辑：

- 没有开启链式代理时，根据端口自己的 `routeMode` 生成 listener：
  - `rule`：listener 使用 `rule` 指向端口专属 `sub-rules`，按订阅 rules / sub-rules 分流。
  - `global`：listener 使用 `proxy` 指向该端口绑定订阅的目标代理组/节点，该端口全部流量走代理，不再经过 rules。
  - `direct`：listener 使用 `proxy: DIRECT`，只让当前端口直连，不切换 Mihomo 顶层直连模式。
- 开启端口级链式代理：listener 使用 `proxy` 直接指向链式出口节点，进入该端口的流量走全局链式出口，不再走订阅 rules，且优先级高于 `routeMode`。
- 端口代理的运行监听地址跟随设置里的 `允许局域网连接`：
  - `allow-lan=true`：端口代理 listener 监听 `0.0.0.0`，允许局域网设备访问；
  - `allow-lan=false`：端口代理 listener 监听 `127.0.0.1`；
  - 设置变化后会重新生成 listeners 并重启核心，新增端口代理也会自动遵循该全局开关。
- 修改端口代理开关、端口、订阅、链式配置时，会重新生成运行配置并重启/刷新核心，确保端口真正打开或关闭。

相关文件：

- `src-tauri/src/config/config.rs`
- `src-tauri/src/config/runtime.rs`
- `src-tauri/src/feat/config.rs`
- `src/pages/ports.tsx`

## 4. 多订阅运行模型

### 概念区分

- `订阅库`
  - 所有已添加的 remote/local/script/merge 配置。
  - 只表示数据源，不代表一定参与运行。

- `启用订阅池`
  - 存储在 `enabled_profile_uids`。
  - 代表这些订阅可以被系统代理、端口代理、虚拟网卡代理选择。
  - 也用于节点页顶部订阅切换和首页订阅轮播。
  - 可为空。
  - 启用不等于运行，只是进入“可选池”。

- `代理入口运行订阅`
  - 系统代理：选择一个启用订阅作为运行订阅。
  - 虚拟网卡代理：选择一个启用订阅作为运行订阅。
  - 端口代理：每个端口代理选择一个启用订阅；多个端口代理可同时引用同一个订阅，也可引用不同订阅。

- `当前运行订阅实例`
  - 用户侧真正应该看到的是“当前有哪些入口实例正在使用哪些订阅”。
  - 系统代理 / TUN 模式下通常只有一个实例。
  - 端口代理模式下可以有多个实例，例如：

    ```text
    A订阅(工作端口)
    A订阅(游戏端口)
    B订阅(下载端口)
    ```

- `最终运行配置`
  - Mihomo 最终仍只加载一个完整 YAML。
  - 二开逻辑会根据当前代理模式和入口实例，把所需订阅、规则、节点组、listener、sub-rules 合成为这一个运行配置。

- `profiles.current`
  - 早期单订阅时代的兼容字段。
  - 二开后不再把它作为用户侧“当前订阅 / 主配置订阅”概念展示。
  - 短期兼容实现中，系统代理 / TUN 开启或切换订阅时会把所选订阅同步到 `profiles.current`，让原有 `enhance()` 流程继续生成该订阅的基础运行配置。
  - 长期建议把 `enhance()` 改造成可接收运行订阅 UID，彻底摆脱固定读取 `profiles.current` 的限制。

### 多订阅处理

- 节点页顶部增加启用订阅选项卡。
- 切换订阅选项卡后，只显示该订阅下的节点组和节点；当端口代理产生端口级运行实例时，也展示 `订阅名(端口代理名称)` 视图。
- 系统代理 / 虚拟网卡代理在代理页选择一个启用订阅后再开启。
- 端口代理添加/编辑时可选择启用订阅中的某一个订阅。
- 启用订阅本身不等于全部都直接参与运行，只有被当前模式或端口代理引用时才进入最终运行配置。
- 端口代理自己的代理组选择状态保存在对应的 `port_proxies[].selected` 中，不再依赖用户侧“当前订阅”。

相关文件：

- `src/pages/profiles.tsx`
- `src/pages/proxies.tsx`
- `src/components/proxy/proxy-groups.tsx`
- `src/components/proxy/use-render-list.ts`
- `src-tauri/src/config/config.rs`
- `src-tauri/src/config/app_config.rs`

## 5. 端口代理规则隔离

### 设计目标

多个端口代理可以绑定不同订阅，且不同端口之间链路相互独立，不能把节点组、规则、节点混在一起。

### 实现方式

- 每个端口代理生成一个独立的 listener。
- 每个 listener 指向独立 `sub-rules`。
- 端口代理绑定的订阅规则会复制成该 listener 专属规则。
- 如果订阅本身带有 `sub-rules`，会复制为端口专属 `sub-rules`，并改写 `SUB-RULE` 引用，避免多个端口共享同名子规则。
- 如果端口代理引用了尚未出现在基础运行配置中的订阅，会把该订阅的：
  - `proxies`
  - `proxy-groups`
  - `proxy-providers`
  - `rule-providers`
  合并进最终运行配置。

### 名称前缀

为避免多个订阅中的节点组、节点、provider 同名冲突，跨订阅合并时会加订阅前缀：

```text
订阅名 - 原名称
```

例如：

```text
布丁猫 - 节点选择
嘉豪CLOUD - 节点选择
```

如果同一个订阅被多个端口代理同时使用，则每个端口代理会额外生成端口级代理组副本：

```text
订阅名(端口代理名称) - 原代理组名
```

例如：

```text
iKuuu_V2(工作端口) - 节点选择
iKuuu_V2(游戏端口) - 节点选择
```

这样每个端口代理拥有独立的 `select` 状态，可以在同一订阅、同一代理组下选择不同节点。真实节点和 provider 不按端口复制，只复用订阅级名称，避免生成大量重复节点。

相关函数：

- `make_subscription_scoped_name`
- `make_port_proxy_scope_prefix`
- `merge_port_scoped_proxy_groups`
- `merge_prefixed_subscription`
- `rewrite_rule_targets`

相关文件：

- `src-tauri/src/config/config.rs`

## 6. 默认规则模板

### 背景

有些 remote 订阅或 local 节点配置只有节点，没有规则。为了让系统代理、TUN、端口代理都能通过规则路径工作，新增默认规则模板能力。

### 默认行为

当导入或读取到的配置没有 `rules` 时，自动补齐：

- `proxy-groups`
- `rules`
- 必要的 `rule-providers`

最小模板示例：

```yaml
proxy-groups:
  - name: 节点选择
    type: select
    proxies:
      - __ALL_PROXIES__
    use:
      - __ALL_PROXY_PROVIDERS__
rules:
  - MATCH,节点选择
```

占位符：

- `__ALL_PROXIES__`：展开为待补规则配置中的全部节点。
- `__ALL_PROXY_PROVIDERS__`：展开为待补规则配置中的全部 proxy provider。

### 内置模板

当前内置多种模板：

- 通用推荐模板：`GEOSITE` / `GEOIP` + 内置 Loyalsoldier `Reject` / `Direct` / `Proxy` 规则集快照兜底，支持在线更新。
- 内置规则集 - 手动选择
- 内置规则集 - 手动 + 自动
- 内置规则集 - 自动测速
- 内置规则集 - 故障转移
- 内置规则集 - 负载均衡

通用推荐模板和 `内置规则集` 系列默认使用随应用打包的 Loyalsoldier 规则集快照作为离线兜底，同时配置为 `http` rule-provider，支持通过规则页更新入口在线更新到同一路径。

这些模板的差异主要在命中 `节点选择` 后如何选节点：

- `select`：手动选节点。
- `手动 + 自动`：`rules` 仍然命中 `节点选择`；`自动选择` 是 `节点选择` 里的一个候选代理组，选择它后再由 `url-test` 自动挑选节点。
- `url-test`：按延迟自动选。
- `fallback`：按顺序故障转移。
- `load-balance`：负载均衡。

### 模板管理

- 内置模板只读。
- 支持新增、编辑、删除自定义模板。
- 选择模板后需要保存才会写入配置并生效。
- 规则模板采用分层模型：
  - **基础模板层**：当前选择的内置模板或自定义模板。内置模板始终只读，只作为稳定基础。
  - **用户补充规则层**：用户从连接页、测试页或规则页弹窗新增的规则，单独保存，不直接修改基础模板。
  - **最终生效模板**：运行时将启用的用户补充规则插入到基础模板 `MATCH` 规则之前。
- 连接页、测试页可以把域名/IP/进程规则添加到“用户补充规则层”，并选择加入哪个通用代理组策略。

### 用户补充规则层

补充规则不再写回 `default_rule_template`，而是保存到独立字段：

```rust
pub default_rule_template_extra_rules: Option<Vec<IRuleTemplateExtraRule>>;
```

建议 YAML 结构：

```yaml
default_rule_template_extra_rules:
  - id: rule_xxx
    enabled: true
    rule: DOMAIN,example.com,节点选择
    source: connection
    created_at: "2026-06-20T00:00:00.000Z"
    updated_at: "2026-06-20T00:00:00.000Z"
```

字段约定：

- `id`：稳定 ID，用于删除、排序、启用/禁用。
- `enabled`：是否参与运行时合并。
- `rule`：完整 Mihomo 规则字符串。
- `source`：来源，当前可为 `connection` / `unlock` / `manual`。
- `created_at` / `updated_at`：用户侧管理辅助信息。

补充规则层只允许引用通用代理组：

- `节点选择`：走当前基础模板的主代理策略。
- `全球直连`：直连。
- `全球拦截`：拒绝连接。

所有内置模板必须包含这些通用代理组，才能保证补充规则在不同基础模板之间可复用。自定义模板如果缺少某个通用代理组，引用该组的补充规则应在 UI 中标记为不可用，运行时也应跳过，避免生成无效配置。

运行时合并规则：

1. 读取当前基础模板 `default_rule_template`。
2. 读取 `default_rule_template_extra_rules` 中 `enabled = true` 的规则。
3. 校验规则目标策略是否存在于基础模板 `proxy-groups`。
4. 将有效补充规则按数组顺序插入到基础模板 `rules` 的第一条 `MATCH` 之前；如果没有 `MATCH`，追加到末尾。
5. 展开 `__ALL_PROXIES__` / `__ALL_PROXY_PROVIDERS__` 占位符并生成最终配置。

“默认规则模板”入口已从设置页高级区域迁移到规则页顶部，避免规则模板管理和规则浏览/编辑能力分散。该入口打开的弹窗使用 Tab 页组织规则模板能力：

- 基础模板：选择内置模板或自定义模板；内置模板只读。
- 用户补充规则：查看、新增、启用/禁用、删除、排序补充规则。

不要在设置页再提供单独的“用户补充规则”入口，避免与“最终生效模板 = 基础模板 + 补充规则层”的模型割裂。连接页、测试页添加的规则仍写入 `default_rule_template_extra_rules`，并在规则页“默认规则模板”弹窗的“用户补充规则”Tab 中统一管理。

### 代理组增强层

订阅的“编辑代理组”采用与默认规则模板一致的分层模型，避免把可更新的基础内容改写为用户内容：

- **基础代理组层**：
  - `remote` 订阅原始配置里的 `proxy-groups` 只读，订阅更新后仍以远端内容为准。
  - `local` 或无规则订阅由默认规则模板生成的 `proxy-groups` 也视为只读基础层；内置规则模板保持只读。
- **用户代理组增强层**：
  - 保存到订阅选项对应的 groups 增强文件，沿用 `prepend` / `append` / `delete` 结构。
  - 用户新增的代理组写入 `prepend` 或 `append`，可以编辑、删除、拖拽排序。
  - 基础代理组不能编辑；删除动作只写入 `delete`，表示隐藏，不改原订阅或内置模板；再次点击可还原。
- **最终有效代理组**：
  - 运行时顺序为 `prepend + 基础代理组过滤 delete + append`。
  - 对 `local` / 无规则订阅，必须先套默认规则模板生成基础代理组，再应用 groups 增强层。
  - 节点页展示也按同一顺序读取最终有效代理组，保证“编辑代理组”保存后与运行配置一致。

这样可以同时满足：

- 远端订阅更新不会覆盖用户新增代理组，也不会被用户编辑污染。
- 内置模板仍然只读，但由模板生成的基础代理组可以被用户隐藏/还原。
- 用户新增代理组是明确的增强层资产，可独立编辑和排序。

### 内置 Loyalsoldier 规则集快照

通用推荐模板和 `内置规则集` 系列模板都使用“内置快照 + 在线更新”模式：打包时内置一份规则集到本地路径，模板中仍使用 `http` rule-provider，Mihomo 可按 `interval` 在线刷新同一路径；规则页“规则集合”弹窗的内置规则集更新按钮则由应用后端直接下载远程文件并写入本地缓存。

```yaml
rule-providers:
  Reject:
    type: http
    behavior: domain
    format: yaml
    url: https://gcore.jsdelivr.net/gh/Loyalsoldier/clash-rules@release/reject.txt
    path: ./ruleset/builtin/loyalsoldier/reject.yaml
    interval: 86400
  Direct:
    type: http
    behavior: domain
    format: yaml
    url: https://gcore.jsdelivr.net/gh/Loyalsoldier/clash-rules@release/direct.txt
    path: ./ruleset/builtin/loyalsoldier/direct.yaml
    interval: 86400
  Proxy:
    type: http
    behavior: domain
    format: yaml
    url: https://gcore.jsdelivr.net/gh/Loyalsoldier/clash-rules@release/proxy.txt
    path: ./ruleset/builtin/loyalsoldier/proxy.yaml
    interval: 86400
```

资源文件位于：

- `src-tauri/resources/ruleset/builtin/loyalsoldier/reject.yaml`
- `src-tauri/resources/ruleset/builtin/loyalsoldier/direct.yaml`
- `src-tauri/resources/ruleset/builtin/loyalsoldier/proxy.yaml`

应用启动时会把这些打包资源复制到 `app_home_dir()/ruleset/builtin/loyalsoldier/`，供 Mihomo 运行配置按相对路径优先加载；在线更新会继续写回这个目录。规则页的“规则集合”弹窗会列出 `Reject` / `Direct` / `Proxy` 三个内置规则集，每一栏都有独立更新按钮，也保留“更新内置规则集”批量入口。这里更新的是本地缓存文件，不依赖当前 Mihomo 运行配置是否已经加载对应 provider，也不会因为运行配置缺少 `Reject` / `Direct` / `Proxy` 而拦截更新。运行配置后续加载这些 provider 时，会直接使用该目录中的缓存文件。旧配置中保存的 Loyalsoldier 远程 `http` provider 或上一版纯本地 `file` provider，会在前端和 Rust 运行时归一化为上述“内置路径 + 在线更新 URL”的 `http` provider，保留兼容性。

内置规则集更新命令：

- `get_builtin_rule_sets`：读取本地缓存状态，返回每个规则集的本地路径、是否存在、规则数量、更新时间和校验错误。
- `update_builtin_rule_sets`：按名称更新指定内置规则集，未传名称时更新全部；下载后校验 YAML `payload`，再用临时文件替换本地缓存，并保留 `.bak` 备份用于失败恢复。

私有/局域网地址直连规则会固定前置到所有内置模板的规则列表顶部，覆盖：

- `GEOSITE,private`
- `.local` / `.lan`
- IPv4 私有、回环、链路本地、CGNAT、多播网段
- IPv6 回环、ULA、链路本地网段

这样无论使用通用推荐模板还是内置规则集模板，局域网、路由器、NAS、Docker/虚拟网卡等私有地址都不会误走代理。

相关文件：

- `src/utils/default-rule-template.ts`
- `src/pages/rules.tsx`
- `src/components/setting/mods/default-rule-template-viewer.tsx`
- `src-tauri/src/utils/subscription.rs`
- `src-tauri/src/enhance/mod.rs`
- `src-tauri/src/config/prfitem.rs`

## 7. 链式代理

### 原链式代理

原项目链式代理基于 Mihomo `dialer-proxy`：

```text
浏览器 -> 入站端口 -> 节点 A -> 节点 B -> 节点 C -> 目标网站
```

原链式代理主要面向系统代理当前入口，属于单条全局链。

### 二开后的端口级链式代理

端口代理支持端口级链式代理：

- 每个端口代理可以配置自己的链式节点列表。
- 一个端口代理开启链式代理后，该端口的所有流量直接走链式出口。
- 端口链式代理与该端口绑定，不影响其他端口代理。
- 链式代理使用端口作为入站，但不先经过端口代理订阅 rules。
- 在 `代理` 页切换到端口代理页签时，顶部 `链式代理` 按钮会打开右侧链式配置面板，并作用于当前选中的端口代理。
- 端口代理为 `直连` 模式时不配置链式代理；需要先切换到 `规则` 或 `全局` 模式。

示例：

```text
浏览器 -> 10001 -> A -> B -> C -> 目标网站
浏览器 -> 10002 -> D -> E -> 目标网站
```

相关文件：

- `src/pages/ports.tsx`
- `src/components/proxy/proxy-chain.tsx`
- `src-tauri/src/config/config.rs`
- `src-tauri/src/config/runtime.rs`

## 8. 剪贴板导入节点/订阅

### 支持导入内容

剪贴板导入按钮位于订阅页。

支持：

- 远程订阅 URL：`http(s)://...`
- `clash://` / `clash-ultra://` 中携带的订阅 URL
- Clash/Mihomo YAML
- Base64 V2Ray 订阅
- sing-box JSON
- 单行或多行节点 URI

支持的 URI 协议包括：

- `ss`
- `ssr`
- `vmess`
- `vless`
- `trojan`
- `anytls`
- `hysteria` / `hy`
- `hysteria2` / `hy2`
- `tuic`
- `wireguard` / `wg`
- `http` / `https`
- `socks` / `socks5`

### 导入类型

- 剪贴板是远程订阅 URL：按 `remote` 订阅导入，支持更新。
- 剪贴板是节点或完整配置：创建 `local` 配置。
- 同一个订阅重复导入时支持共存，并自动改名避免重名。
- 导入成功后会加入启用订阅池；为了兼容原项目流程，导入完成后仍可能同步一次 `profiles.current`。

相关文件：

- `src/pages/profiles.tsx`
- `src/utils/uri-parser/*`
- `src-tauri/src/cmd/profile.rs`
- `src-tauri/src/config/prfitem.rs`
- `src-tauri/src/utils/subscription.rs`

## 9. 节点页增强

### 多订阅切换

- 启用多个订阅后，节点页顶部展示订阅选项卡。
- 切换订阅后，下方只展示该订阅的节点组和节点。
- 节点页顶部不再承载 `规则 / 全局 / 直连 / 链式代理` 控制；这些入口统一放在 `代理` 页，避免节点浏览页和运行入口配置混在一起。
- 端口代理运行视图只负责展示/切换该端口的端口级代理组状态，端口自己的 `规则 / 全局 / 直连` 和链式代理仍在 `代理` 页端口卡片内配置。

### 节点多选

节点卡片支持类似系统文件选择的多选行为：

- 单击：选择当前节点并清空之前多选。
- `Ctrl` / `Command` + 单击：增减选中节点。
- `Shift` + 单击：连续范围选择。
- 被多选的节点卡片高亮。
- 不使用复选框。

### 右键菜单

节点右键菜单支持：

- 测试延迟
- 测试速度
- 导出到剪贴板
- 删除节点

如果当前已有多个节点被选中，右键菜单作用于已选节点。

相关文件：

- `src/components/proxy/proxy-groups.tsx`
- `src/components/proxy/proxy-render.tsx`
- `src/components/proxy/proxy-item.tsx`
- `src/components/proxy/proxy-item-mini.tsx`

## 10. 延迟测试与测速

### 延迟测试

- 延迟测试恢复使用 Mihomo 原生 delay API。
- 支持单节点和批量节点延迟测试。
- 测试目标使用默认延迟测试 URL，可在设置中配置。

### 下载测速

新增下载测速能力：

- 后端为每个待测速节点创建临时 listener。
- 通过临时 listener 下载测速 URL 数据。
- 计算下载速度并回传前端。
- 支持批量测速、并发控制、超时控制、备用测速源回退。
- 处理部分测速源错误的 `Content-Encoding` 响应，避免解码失败。

设置项：

- `default_speed_test`
- `default_speed_test_concurrency`
- `default_speed_test_timeout`

相关文件：

- `src-tauri/src/feat/clash.rs`
- `src/services/speed.ts`
- `src/hooks/use-proxy-speed-state.ts`
- `src/components/proxy/proxy-head.tsx`
- `src/components/proxy/proxy-item.tsx`
- `src/components/proxy/proxy-speed-error-dialog.tsx`

## 11. 测试页增强

### 测试入口选择

测试页新增运行入口选择：

- 系统网络
- 当前开启的端口代理

选择端口代理时，测试流量会通过该端口代理入口发起。

### 自定义测试项

- 支持添加自定义测试项。
- 支持编辑名称和地址。
- 支持删除。
- 内置测试项也支持右键编辑/删除逻辑，删除内置项会记录隐藏状态。
- 单个测试项可以重复测试，状态会随测试刷新。

### 规则模板联动

测试项右键菜单支持把域名加入默认规则模板的“用户补充规则层”，并选择目标通用代理组策略。

### 测试项视觉状态

- 测试项卡片在浅色/深色默认主题下分别优化状态色和结果色，避免 `待测试 / 测试中 / 成功 / 失败` 在卡片背景上不明显。
- 深色模式下测试卡片的白色高光改为更柔和的散射/羽化效果，避免局部扫光过亮。
- 测试页动效需要与浅色模式保持一致；深色模式只调整亮度、透明度和背景质感，不应直接移除动效。

相关文件：

- `src/pages/unlock.tsx`
- `src/components/test/test-box.tsx`
- `src/components/test/test-item.tsx`
- `src/pages/_layout/hooks/use-custom-theme.ts`
- `src-tauri/src/cmd/media_unlock_checker/*`
- `src/utils/default-rule-template.ts`

## 12. 连接页增强

连接页右键菜单新增把连接信息加入默认规则模板的“用户补充规则层”：

- 主机名：`DOMAIN`
- 目标 IP：`IP-CIDR` / `IP-CIDR6`
- 进程名：`PROCESS-NAME`
- 进程路径：`PROCESS-PATH`

添加时需要选择加入哪个通用代理组策略，规则不会直接修改基础模板。

相关文件：

- `src/pages/connections.tsx`
- `src/components/connection/*`
- `src/utils/default-rule-template.ts`

## 13. 首页调整

### 订阅卡轮播

- 首页订阅卡不再只展示早期单订阅字段 `profiles.current`。
- 改为展示所有已启用订阅。
- 多个启用订阅时自动轮播。

### 当前代理卡轮播

- 端口代理模式下，当前代理卡展示已开启端口代理。
- 多个端口代理时自动轮播。
- 卡片标题显示端口代理名称。

### 卡片命名

- `网络设置` 改为 `代理模式`。
- `代理模式卡` 改为 `分流规则卡`。
- 规则模式文案调整为 `规则分流`。

### 首页卡片排版约束

- 首页卡片尺寸以当前代理卡、IP 信息卡为统一基准；首页设置里勾选其它卡片后，也不应该改变同一栅格内卡片的整体尺寸。
- 调整卡片视觉时优先修改卡片内部 header、图标、光影、留白和内容密度，不要挤占 `FluxStage` 的空间，不要改变首页外围布局尺寸。
- `home-enhanced-card__ambient` 作为纯内部装饰层，高度应保持为 `0`，避免它参与布局把卡片撑高。
- 当首页只显示两个卡片时，不应因为卡片 header 或底部间距过大导致出现滚动条。

相关文件：

- `src/pages/home.tsx`
- `src/components/home/enhanced-card.tsx`
- `src/components/home/home-profile-card.tsx`
- `src/components/home/current-proxy-card.tsx`
- `src/components/home/proxy-tun-card.tsx`
- `src/locales/zh/home.json`

## 14. 主题与 UI 二开

### 主题预设

新增/扩展多套主题预设，例如：

- 默认主题
- 液态玻璃
- 日系漫画
- 赛博朋克
- 其他实验风格主题

主题预设目标不只是改颜色，也包括组件边框、阴影、背景、卡片质感、菜单和节点卡片状态等样式。

### 默认主题模式

- 新安装、配置缺失或配置异常时，默认主题模式为 `dark`。
- 用户显式选择 `light` 时继续使用浅色模式。
- 用户显式选择 `system` 时仍跟随系统浅色/深色，不强制改成深色。
- 前端预加载、Tauri 窗口初始化脚本、后端默认配置和设置页主题切换器需要保持同一个默认值，避免启动时先闪浅色再切深色，或设置页选中态与实际主题不一致。

相关文件：

- `src-tauri/src/config/app_config.rs`
- `src-tauri/src/utils/resolve/window.rs`
- `src-tauri/src/utils/resolve/window_script.rs`
- `src/services/preload.ts`
- `src/components/setting/mods/theme-mode-switch.tsx`

### 注意事项

- 主题只应该影响界面样式，不应该影响核心代理功能。
- 下拉框、弹窗、右键菜单宽度需要避免被全局主题样式撑满应用宽度。
- 需要保证浅色、深色、系统模式有明显差异。
- 节点选中态、按钮状态、文字颜色在所有主题下都要可读。

### 默认主题运行时视觉优化

- 默认主题的浅色/深色基础风格通过 `use-custom-theme.ts` 注入运行时 CSS，统一页面背景、卡片、按钮、开关、Tabs、节点卡、测试卡、解锁页和代理页的视觉质感。
- 默认深色模式应避免明显条纹线；背景以柔和渐变、低透明度光晕和羽化高光为主。
- 浅色模式与深色模式的卡片/节点/测试页动效保持一致；深色模式只降低亮度和透明度，不应因为模式不同而缺失动效。
- 深色模式开关组件需要强化启用/未启用区分：轨道、拇指、内发光和 checked 态颜色都要有可见差异。
- `DEFAULT_FRESH_MINT_PERSONALITY_CSS`、`TEST_PAGE_DARK_SURFACE_CSS`、`UNLOCK_PAGE_DARK_FEATHER_CSS`、`PROXIES_PAGE_DARK_SHINE_CSS`、`DEFAULT_CARD_MOTION_SYNC_CSS` 等运行时 CSS 负责默认主题的细节补强。

### 默认主题文字可读性兜底

- 运行时同步维护以下文字变量：
  - `--text-primary`
  - `--text-secondary`
  - `--text-disabled`
  - `--text-inverse`
- `TEXT_CONTRAST_GUARD_CSS` 放在运行时样式末尾，作为普通文本可读性兜底：
  - 浅色模式避免白字/浅色字落在浅背景上不可读；
  - 深色模式避免黑字/深色字落在深背景上不可读；
  - 覆盖 Typography、列表、表格、输入框、菜单、Chip、placeholder、disabled 等常规文本；
  - 不覆盖 `error` / `success` / `warning` / `info` 等语义状态色。
- 后续修改主题时，普通文本应优先使用主题语义变量，不要在组件内硬编码 `#fff` / `#000`。

### UI 轻量优化开关

- 轻量模式设置中新增 `enable_ui_lightweight_optimizations`，默认开启。
- 该开关只影响前端刷新频率、动效密度和连接数据展示方式，不改变 Mihomo 运行模式、订阅合并或端口代理生成逻辑。
- 开启后，页面不可见时暂停/降低高频刷新，首页卡片、FluxStage、Dock 流量胶囊和端口代理页连接视图会优先使用轻量摘要数据。
- 连接数据轻量化目标是减少无流量或后台状态下 WebView 的内存和 CPU 波动；需要完整连接明细时可关闭该开关，回到原始 `connections` 数据流。
- UI 轻量优化与“立即进入轻量模式 / 自动进入轻量模式”是两层概念：前者是常驻的前端性能策略，后者是窗口关闭后进入更低资源占用的应用状态。

相关文件：

- `src/components/setting/mods/lite-mode-viewer.tsx`
- `src/hooks/use-connection-data.ts`
- `src/providers/app-data-provider.tsx`
- `src/services/query-client.ts`
- `src/components/home/clash-info-card.tsx`
- `src/components/home/current-proxy-card.tsx`
- `src/components/home/flux/flux-stage.tsx`
- `src/components/layout/dock-traffic.tsx`
- `src/pages/ports.tsx`

相关文件：

- `src/components/setting/mods/theme-presets.ts`
- `src/components/setting/mods/theme-viewer.tsx`
- `src/components/setting/mods/theme-mode-switch.tsx`
- `src/pages/_layout/hooks/use-custom-theme.ts`
- `src/assets/styles/index.scss`
- `src/assets/styles/layout.scss`
- `src/components/proxy/proxy-item.tsx`
- `src/components/proxy/proxy-item-mini.tsx`
- `src/pages/profiles.tsx`

## 15. Flux / Dock UI 实验

当前分支还有一组 UI 重构实验：

- Flux glass 首页舞台背景。
- macOS 风格 Dock 导航。
- 页面切换圆盘动画。
- 默认窗口尺寸调整。
- 图标替换为猫形图标。
- 左上角 `New` 更新提示在所有模式下保持红色，并收窄按钮宽度。
- Dock 鱼眼放大需要保持图标清晰，避免放大后模糊。
- FluxStage 线上运动元素由普通圆点改为数据包图标。
- 内核球猫眼增加眨眼动画，当前周期约 `5.4s`，并遵守 `prefers-reduced-motion`。

### FluxStage 节点玻璃球

- FluxStage 每个节点增加透明玻璃 / 水晶 / 琥珀 3D 质感，通过内部高光、折射层、内阴影和 hover 上浮实现。
- 只修改节点内部视觉表现，不改变 FluxStage 外围容器尺寸、节点尺寸和节点布局位置。
- 节点外轮廓必须保持正圆：
  - `borderRadius: 50%`
  - `aspectRatio: 1 / 1`
  - `flex: 0 0 auto`
- 不要用不规则圆角或椭圆渐变改变节点外形；水滴、玻璃、琥珀效果应由内部圆形高光和折射层完成。

相关文件：

- `src/components/home/flux/*`
- `src/components/layout/dock-item.tsx`
- `src/components/layout/dock-traffic.tsx`
- `src/components/layout/update-button.tsx`
- `src/pages/_layout.tsx`
- `src/assets/styles/layout.scss`
- `src-tauri/icons/icon.icns`
- `src/assets/image/icon_dark.svg`
- `src/assets/image/icon_light.svg`

## 16. 后端配置字段汇总

新增或扩展的 应用配置字段主要有：

```rust
pub theme_preset: Option<String>;
pub default_speed_test: Option<String>;
pub default_speed_test_concurrency: Option<u8>;
pub default_speed_test_timeout: Option<u64>;
pub test_list: Option<Vec<IVergeTestItem>>;
pub port_proxies: Option<Vec<IVergePortProxy>>;
pub enabled_profile_uids: Option<Vec<String>>;
pub system_proxy_profile_uid: Option<String>;
pub tun_proxy_profile_uid: Option<String>;
pub default_rule_template: Option<String>;
pub default_rule_template_key: Option<String>;
pub default_rule_template_extra_rules: Option<Vec<IRuleTemplateExtraRule>>;
pub rule_template_items: Option<Vec<IRuleTemplateItem>>;
pub enable_auto_light_weight_mode: Option<bool>;
pub auto_light_weight_minutes: Option<u64>;
pub enable_ui_lightweight_optimizations: Option<bool>;
pub subscription_user_agent: Option<String>;
```

字段说明：

- `enabled_profile_uids`：订阅启用池，只表示可被代理入口选择。
- `system_proxy_profile_uid`：系统代理入口选择的运行订阅 UID。
- `tun_proxy_profile_uid`：虚拟网卡代理入口选择的运行订阅 UID。
- `port_proxies[].subscriptionUid`：端口代理入口选择的运行订阅 UID。
- `port_proxies[].routeMode`：端口代理自己的路由策略，可为 `rule` / `global` / `direct`，只影响当前 listener，不修改 Mihomo 顶层 `mode`。
- `port_proxies[].selected`：端口代理自己的代理组选择状态，`name` / `now` 使用运行时端口级名称，避免污染订阅自身的 `profiles.current.selected`。
- `enable_auto_light_weight_mode` / `auto_light_weight_minutes`：窗口关闭后自动进入轻量模式的开关与延迟。
- `enable_ui_lightweight_optimizations`：UI 轻量优化开关，默认 `true`，控制前端高频刷新、连接数据摘要和部分非必要动效，不影响代理核心功能。
- `subscription_user_agent`：全局订阅 User-Agent。设置后作为所有订阅拉订阅时的 UA fallback（订阅级 UA 优先于它），详见第 23 章。

相关文件：

- `src-tauri/src/config/app_config.rs`
- `src/types/global.d.ts`

## 17. 运行逻辑重点

### Mihomo 最终仍只有一个运行配置

无论启用多少订阅、开启多少端口代理，最终交给 Mihomo 的仍是一个完整 YAML 运行配置。

二开逻辑是在生成这个最终 YAML 时：

1. 先根据当前实际运行模式确定入口实例：
   - 系统代理：`system_proxy_profile_uid` 对应的一个订阅。
   - 虚拟网卡代理：`tun_proxy_profile_uid` 对应的一个订阅。
   - 端口代理：所有已开启 `port_proxies` 各自绑定的订阅。
2. 系统代理 / TUN 当前仍通过把入口选择同步到 `profiles.current` 走原 `enhance()` 兼容路径。
3. 端口代理根据开启的端口代理加载其绑定订阅。
4. 跨订阅合并时给节点组、节点、provider 加 `订阅名 - 原名称` 前缀。
5. 同一订阅被多个端口代理引用时，再为代理组生成端口级副本：`订阅名(端口代理名称) - 原代理组名`。
6. 为每个端口代理生成独立 listener。
7. 为每个 listener 生成独立 sub-rule。
8. 如端口代理开启链式代理，则 listener 直接指向端口级链式出口。
9. 端口级代理组的 `now` 从该端口代理自己的 `selected` 恢复；旧数据才回退读取兼容层 `profiles.current.selected`。

### 规则模式关系

- 系统代理 / TUN：仍可以使用 Mihomo 顶层 `rule` / `global` / `direct` 模式。
- 端口代理运行时：Mihomo 顶层 `mode` 会保持/强制为 `rule`，避免托盘、快捷键或其它入口把内核切到 `global` / `direct` 后绕过端口 listener 的专属规则。
- 端口代理自己的 `规则 / 全局 / 直连` 不再依赖 Mihomo 顶层 `mode`，而是写入 `port_proxies[].routeMode` 后在生成 listener 时生效：
  - `rule`：当前端口走 listener `rule` / `sub-rules`；
  - `global`：当前端口 listener 直接 `proxy` 到该端口的目标代理组/节点；
  - `direct`：当前端口 listener 直接 `proxy: DIRECT`。
- 端口级链式代理：本质是该端口的全局链式出口，不再经过订阅 rules，并且优先级高于 `routeMode`。

### UI 轻量优化运行规则

UI 轻量优化是前端运行时策略，重点控制数据订阅和渲染压力：

- `use-connection-data.ts` 在轻量策略下优先提供摘要数据，避免无流量时仍持续推动完整连接大对象渲染。
- 首页当前代理卡、FluxStage 和端口代理页会按页面可见性控制连接数据订阅；页面不可见时暂停或降频。
- Dock 流量胶囊在空闲状态下复用最近一次样本，并降低内存/流量指标刷新频率。
- `app-data-provider.tsx` 和 `query-client.ts` 调整缓存、轮询、`staleTime` / `gcTime`，减少后台常驻查询压力。
- 如果需要排查连接明细丢失、实时性不足或动态图表不刷新，先确认设置页轻量模式中的“启用界面轻量优化”是否开启。

## 18. 已知注意点与后续建议

1. `sub-rules`、`listeners.rule` 依赖 Mihomo 内核支持，打包时需要确保内核版本支持。
2. 多订阅合并时要严格避免把运行时加前缀后的节点组写回原订阅文件。
3. 端口代理关闭后必须确认运行配置中对应 listener 被移除，并确保核心释放端口。
4. 主题样式不要写过宽的全局选择器，避免影响 MUI Select/Menu/Dialog 宽度。
5. 节点删除/导出/导入需要保持协议解析和 YAML 序列化一致，否则导出的节点可能无法再次导入。
6. 默认规则模板修改后，需要重新应用运行配置才能影响端口代理和无规则订阅。
7. 端口代理模式下如果访问被直连，优先检查：
   - 端口代理绑定的订阅是否正确；
   - 端口代理自己的 `routeMode` 是否为 `direct`；
   - 该订阅 rules 是否命中 DIRECT；
   - 是否开启了端口级链式代理；
   - 运行配置里 listener 是 `rule` 还是 `proxy`；
   - 合并后的规则目标是否被正确加前缀。
8. 端口代理开启时 Mihomo 顶层 `mode` 应保持为 `rule`；端口自己的 `全局/直连` 通过 listener `proxy` 实现，不要把顶层模式切到 `global/direct`。
9. 默认主题文字颜色应通过主题变量和 `TEXT_CONTRAST_GUARD_CSS` 保证可读，避免在组件内硬编码普通文本白色/黑色。
10. FluxStage 节点后续做 3D/水滴/玻璃效果时，只能改内部高光和折射层，不要改变节点外轮廓或外围布局尺寸。
11. 运行时注入 CSS 的顺序很重要；兜底可读性样式应保持在较后位置，避免被 Emotion/MUI 动态样式覆盖。
12. 视觉优化优先改组件内部层（阴影、渐变、图标、文字层级、hover/active 状态），不要随意改页面外层容器尺寸，否则会破坏首页/FluxStage/Dock 的整体排版。
13. 默认主题模式现在以深色为缺省值；不要只改前端或只改后端的默认值，否则可能导致启动背景、React 初始主题和设置页选中态不一致。
14. 本地构建不需要 updater 签名，应使用 `pnpm run build:local` / `pnpm run build:fast:local`；正式 release 构建才使用 `pnpm build` 并配置 `TAURI_SIGNING_PRIVATE_KEY`。
15. 生产构建后的前端 WebView 在系统中可能显示为 `tauri://localhost`，它相当于开发模式下 `localhost:3300` 的打包前端，不代表外部网站或额外服务。
16. 订阅页“导入”按钮只要求文字颜色与旁边“新建”按钮一致，浅色/深色模式都不要额外改按钮背景，避免破坏现有按钮层级。
17. UI 轻量优化默认开启；新增高频数据面板、动画或轮询请求时，需要接入页面可见性和 `enable_ui_lightweight_optimizations`，避免空闲状态内存持续上涨。

## 19. 常用检查命令

前端检查：

```bash
./node_modules/.bin/biome format --write <changed-files>
./node_modules/.bin/tsc --noEmit --pretty false
pnpm exec eslint -c eslint.config.ts <changed-files>
pnpm exec tsc --noEmit --pretty false
```

后端检查：

```bash
cargo check --manifest-path src-tauri/Cargo.toml
```

本地生产构建（不生成 updater 签名产物）：

```bash
source ~/.nvm/nvm.sh
nvm use 22.23.0
pnpm run build:local
open "target/release/bundle/macos/Clash Ultra.app"
```

`build` / `build:fast` / `build:local` / `build:fast:local` 都会通过 pnpm lifecycle 自动先执行 `scripts/prebuild.mjs`，从本地 `crates/clash-ultra-service-ipc` 构建 service 三件套并复制到打包资源目录。

快速本地构建：

```bash
source ~/.nvm/nvm.sh
nvm use 22.23.0
pnpm run build:fast:local
open "target/fast-release/bundle/macos/Clash Ultra.app"
```

正式发布构建：

```bash
source ~/.nvm/nvm.sh
nvm use 22.23.0
export TAURI_SIGNING_PRIVATE_KEY=...
export TAURI_SIGNING_PRIVATE_KEY_PASSWORD=...
pnpm build
```

查看运行配置相关问题时，重点检查生成后的：

```yaml
listeners:
sub-rules:
proxies:
proxy-groups:
rule-providers:
rules:
```

## 20. 同一订阅多端口代理的端口级运行视图

已确认采用“前端端口运行视图 + 后端端口级代理组隔离”的组合方案。

### 目标

当多个端口代理选择同一个订阅时，每个端口代理都应该拥有独立的代理组选择状态，避免出现：

```text
10001 和 10002 都绑定 A 订阅，但二者共享 A 订阅里的同一个 select 代理组当前节点
```

最终效果：

```text
10001 -> A订阅(工作端口) - 节点选择 -> 美国01
10002 -> A订阅(游戏端口) - 节点选择 -> 日本01
```

### 前端显示规则

节点页面顶部订阅/运行视图按运行入口动态生成。

显示规则：

```text
同一订阅只被一个端口代理引用：订阅名
同一订阅被多个端口代理引用：订阅名(端口代理名称)
```

例如：

```text
A订阅
B订阅(工作端口)
B订阅(ChatGPT端口)
```

规则：

- 一个开启并绑定订阅的端口代理 = 一个端口代理运行视图。
- 端口代理运行视图只在端口代理模式实际生效时展示；系统代理 / 虚拟网卡模式下，不用端口代理视图遮蔽对应订阅。
- 同一订阅只被一个端口代理引用时，页签显示订阅名；同一订阅被多个端口代理引用时，才显示多个同名订阅的端口视图，并用端口代理名称区分。
- 节点页页签顺序按订阅页的订阅顺序展开；被端口代理使用的订阅不会统一追加到最后。
- 端口视图只展示运行配置中该端口代理自己的 scoped proxy-groups。
- 已被开启端口代理引用的订阅，不再额外显示一个原订阅视图，避免出现 `A订阅` 与 `A订阅(端口代理)` 重复。
- 未被开启端口代理引用的启用订阅，仍显示原订阅视图，展示订阅本身的节点组。
- 端口代理运行视图里，运行时真实代理组名仍保留 `订阅名(端口代理名称) - 原代理组名`，但节点页展示层会去掉运行前缀，只显示原代理组名；所有 API 调用、测速、选择、定位仍使用真实名称。

### 后端生成规则

Mihomo 最终仍只加载一个完整运行配置。端口代理模式下，生成运行配置时按：

```text
端口代理 ID + 订阅 UID
```

生成端口级代理组副本。

命名格式：

```text
订阅名(端口代理名称) - 原代理组名
```

处理原则：

- `proxy-groups`：生成端口级副本，用于隔离 select/url-test/fallback 等组状态。
- `rules` / `sub-rules`：每个 listener 使用自己的 sub-rule，并把规则目标改写到端口级 proxy-groups。
- `proxies` / `proxy-providers`：继续复用订阅级前缀后的真实节点/provider，避免重复复制大量节点配置。
- `rule-providers`：继续复用订阅级前缀后的 provider，并改写 `RULE-SET` 引用。
- 端口级链式代理仍是 listener 直接指向链式出口，不先经过订阅 rules。

### 选择状态

端口运行视图里的节点选择通过 Mihomo API 写到端口级代理组，例如：

```text
A订阅(工作端口) - 节点选择 -> 美国01
A订阅(游戏端口) - 节点选择 -> 日本01
```

这样 Mihomo 会认为它们是两个不同代理组，选择状态互不影响。

当前持久化策略把端口级选择状态保存到对应 `port_proxies[].selected`，保存的 groupName 是运行时端口级 group 名，避免污染订阅自身的 `profiles.current.selected` 兼容状态。

## 21. 项目品牌化与运行产物命名

当前二次开发项目的用户可见品牌已统一为：

```text
显示名：Clash Ultra
包名/slug：clash-ultra
Bundle Identifier：app.clash-ultra.desktop
默认数据目录名：clash-ultra
开发服务端口：3300
```

主要改动范围：

- Tauri 应用名、包标识、发布产物名改为 `Clash Ultra` / `clash-ultra`。
- Rust workspace 内部自研 crate 已改为 `clash-ultra-*` / `tauri-plugin-clash-ultra-sysinfo`。
- Linux desktop 模板改为 `src-tauri/packages/linux/clash-ultra.desktop`。
- Windows/macOS/Linux 打包配置中的应用标识已统一为 `app.clash-ultra.desktop`。
- README、Issue 模板、CI 发布标题、安装包/便携包命名已替换为 Clash Ultra。
- 开发特性名从 `verge-dev` 改为 `ultra-dev`，脚本临时目录从 `node_modules/.verge` 改为 `node_modules/.ultra`。
- 开发前端端口从 `3000` 改为 `3300`，对应 `vite.config.mts`、`tauri.conf.json` 的 `devUrl`、开发环境 CORS 白名单和 Dev Container 端口转发。
- 应用数据目录从 `app.clash-ultra.desktop` 调整为更独立的 `clash-ultra`；开发模式为 `clash-ultra-dev`。首次启动时会把当前分支旧数据目录 `app.clash-ultra.desktop` / `app.clash-ultra.desktop.dev` 迁移到新目录。
- Deep Link 同时保留通用 `clash://` 兼容入口和独立 `clash-ultra://` 入口；Windows 注册表、Linux desktop MimeType 和 Linux `mimeapps.list` 初始化都覆盖两个 scheme。
- Linux deb/rpm 打包配置不再声明与自身 `clash-ultra` 冲突或替换，避免独立包自冲突。
- Windows 安装器只结束 Clash Ultra 自己的服务和 `ultra-mihomo*` 进程，不再结束通用 `clash-meta*` 进程，避免误伤其他应用。
- Windows 安装器只处理 Clash Ultra 自己的运行进程、服务、快捷方式、注册表和自动启动任务；安装/更新阶段不删除应用数据目录。卸载时只有用户勾选删除应用数据才移除 `clash-ultra` / 早期 `app.clash-ultra.desktop` 数据目录。
- Windows 便携包脚本优先打包 Tauri 产物 `Clash Ultra.exe`，并兼容旧的 `clash-ultra.exe` 文件名。
- 默认深色主题仍通过配置模板 `theme_mode: dark` 生效。

### 应用配置与前端运行标识

为了减少运行时和 DevTools 中的旧项目痕迹：

- 应用级配置文件统一为 `ultra.yaml`。
- 不再自动迁移旧上游配置文件名；首次启动只读取 Clash Ultra 当前配置文件，避免继续保留旧项目兼容包袱。
- 主题预注入全局变量、HTML 根节点数据属性、前端内部事件通道、自定义主题 style 节点、调试开关缓存均统一使用 `ultra` / `ULTRA` 命名。
- 前端应用配置 Hook 路径改为 `src/hooks/use-app-config.ts`，Tauri 命令改为 `get_ultra_config` / `patch_ultra_config`。
- Rust 应用配置模块文件改为 `src-tauri/src/config/app_config.rs` / `src-tauri/src/cmd/app_config.rs`，生成到 Mihomo 配置中的端口代理扩展字段使用 `x-ultra-port-proxy-*`。

### Mihomo sidecar 命名

为了减少原项目痕迹，应用内置 Mihomo sidecar 名称已从旧名称迁移为：

```text
ultra-mihomo
ultra-mihomo-alpha
```

相关位置：

- `src-tauri/tauri.conf.json`
- `src-tauri/tauri.linux.conf.json`
- `scripts/prebuild.mjs`
- `scripts/portable.mjs`
- `scripts/portable-fixed-webview2.mjs`
- `src-tauri/src/config/app_config.rs`
- `src/components/setting/mods/clash-core-viewer.tsx`
- `src-tauri/src/enhance/chain.rs`
- `src-tauri/src/utils/dirs.rs`

当前策略：

- 只接受 Clash Ultra 当前核心名：`ultra-mihomo` / `ultra-mihomo-alpha`。
- 无效或缺失的 `clash_core` 会自动回退到 `ultra-mihomo`。
- 本地 socket/pipe 使用 `ultra-mihomo.sock` / `\\.\pipe\ultra-mihomo`，避免继续生成旧命名运行痕迹。

### Service sidecar 独立命名

为避免 Clash Ultra 与原应用同时运行时共用同一个系统服务，服务端 IPC crate 已本地化为：

- crate：`crates/clash-ultra-service-ipc`
- Rust 依赖：`clash-ultra-service-ipc`
- 二进制：
  - `clash-ultra-service`
  - `clash-ultra-service-install`
  - `clash-ultra-service-uninstall`
- Windows 服务名：`clash_ultra_service`
- Unix IPC：`/tmp/clash-ultra/clash-ultra-service.sock`
- Windows pipe：`\\.\pipe\clash-ultra-service`
- macOS launchd id：`app.clash-ultra.desktop.service`
- Linux systemd：`clash-ultra-service.service`
- 安装环境变量：`CLASH_ULTRA_SERVICE_GID`

`scripts/prebuild.mjs` 不再下载上游 service release，而是从本地 crate 构建上述二进制后复制到 `src-tauri/resources` 或 Linux sidecar 目录。安装/卸载脚本只处理 Clash Ultra 自己的服务，不主动删除原应用的服务。Linux 打包路径兼容 Tauri externalBin 的 target-triple 后缀，运行时会同时查找无后缀和 `-{target_triple}` 后缀的 service install/uninstall 二进制；Linux service installer 内部也会同时兼容无后缀与 target-triple 后缀的 service 主程序，deb/rpm 的 post-install / pre-remove 脚本同样兼容两种文件名。

交互策略：

- Release 包内置 `clash-ultra-service`、`clash-ultra-service-install`、`clash-ultra-service-uninstall`。
- 安装应用时不强制注册系统服务，避免安装器阶段触发额外权限、安全拦截或平台差异问题。
- 服务安装/卸载交互保持原项目逻辑：应用启动、开启 TUN、托盘菜单或快捷键入口都不会自动提权安装服务。
- 如果当前既不是管理员运行、服务也不可用，TUN / 虚拟网卡入口保持不可用；用户需要在设置页高级维护入口手动点击“安装服务”。
- 启动时如果读取到当前配置中的 `enable_tun_mode: true`，但当前没有管理员权限且服务不可用，会按原项目逻辑自动关闭 TUN 并保存配置，避免反复启动失败。
- 托盘里的 TUN 菜单项会根据管理员权限或 service 可用状态启用/禁用，保持与原项目一致。
- 与原项目的差异仅在服务二进制来源和命名：原项目从上游下载 service IPC release，Clash Ultra 改为从本地 `crates/clash-ultra-service-ipc` 构建独立命名的 service。

### 暂时保留的上游痕迹

以下内容暂时不强行改名，避免破坏依赖或历史记录可追溯性：

- 上游 Git 依赖 URL：`tauri-plugin-mihomo`、`sysproxy-rs`、`clash-verge-logger`。
- 历史更新日志 `docs/Changelog.history.md` 中的旧项目记录。

已清理用户可见 README/docs 中的旧项目致谢条目、上游推广段落、发布通知中的旧推广域名，以及托盘/页面版本字段中的 `vergeVersion` 内部 key，统一改为 `appVersion`；设置页 i18n 分组从 `settings.components.verge` 改为 `settings.components.app`。旧上游配置文件名和旧核心名迁移兼容已移除。


## 22. 双模式（原配置 + 节点副本）

### 目标

让用户可以对**任意自带规则的订阅**（local 或 remote）一键开启双模式：保留原配置不动，同时建立一个**只有节点、不带规则**的副本。开启后可以用卡片上的两个反向箭头按钮在两个形态间自由切换。

判断标准只有一个：**订阅最终配置里有没有 `rules`**（原始文件 + rules seq 覆盖层合并后非空）。无规则的订阅本来就在用默认模板，无需也不允许开启双模式。

### 核心原理：切换的本质是"换源文件"，不是"改规则"

理解双模式的关键是：**它不改写任何规则，也不修改 enhance 合成链，只是在读取订阅时多了一次"选文件"的动作。**

这套机制能成立，依赖项目已有的一个既定行为——`ensure_default_rule_template_with_template()`：

- 当 enhance 合成时检测到**最终配置里没有 `rules`**，就自动套用默认三态规则模板（节点选择 / 自动选择 / 故障转移 / 全球直连 / 全球拦截，自带 rule-providers）。
- 因此，只要准备一份"只有节点、没有 rules"的 YAML，让它参与正常合成，就自然得到"默认三态规则"形态，无需任何额外开关。

于是双模式被拆成两件独立的事：

1. **造一个无规则文件**：节点副本（`<uid>.nodes.yaml`），只保留 `proxies` + `proxy-providers`。
2. **决定读哪个文件**：原文件 → 原规则体系；副本文件 → 无 rules → 合成时自动套默认模板。

切换形态 = 把读取指针从原文件挪到副本文件，除此之外什么都不做。这也是为什么它能做到"随时切回、两边节点同源"——因为规则从未被破坏，只是切换了输入。

### 数据模型

`PrfItem` 新增两个可选字段：

| 字段 | 含义 |
|---|---|
| `variant_file: Option<String>` | 节点副本文件名。存在即表示已开启双模式 |
| `active_variant: Option<String>` | 当前形态：`None` = 原配置，`Some("copy")` = 节点副本 |

前端对应 `IProfileItem.variant_file` / `active_variant`。旧数据缺省为未开启，完全兼容。

关键读取入口是 `PrfItem::active_file()`：

```rust
pub fn active_file(&self) -> Option<&String> {
    if self.is_copy_active() {              // active_variant == Some("copy")
        self.variant_file.as_ref().or(self.file.as_ref())  // 副本优先，缺失时兜底原文件
    } else {
        self.file.as_ref()                  // 原配置
    }
}
```

所有"读订阅内容"的路径统一走它，这是形态切换能一处生效的根本保证：

- `config/profiles.rs current_mapping()`：主页当前配置
- `config/config.rs read_profile_mapping()`：端口代理订阅
- `cmd/profile.rs read_profile_file()` / `view_profile()`：节点页代理组、查看/编辑页
- `cmd/save_profile.rs save_profile_file()`：编辑保存也写回当前形态文件（否则会出现"编辑默认规则却改到原配置"的错位）

副本由 `build_nodes_snapshot()` 从原配置提取 `proxies` + `proxy-providers` 生成，**并合并 proxies seq 覆盖层**，保证副本节点与用户当前编辑结果一致。remote 订阅更新成功后调用 `refresh_variant_snapshot()` 重建副本，保证两形态节点同源。

### 命令与刷新分流

后端四个命令：

- `profile_has_rules(index) -> bool`：读原文件 + 合并 rules seq 层，判断 `rules` 是否非空。供前端决定是否显示「开启双模式」入口。
- `convert_to_dual_mode(index)`：建立节点副本并写入 `variant_file`，要求订阅自带规则。**开启时默认停在原配置形态**（`active_variant = None`），开启动作本身不切换当前生效配置。
- `switch_dual_mode(index)`：在 `None`（原配置）与 `Some("copy")`（副本）之间切换 `active_variant`。
- `disable_dual_mode(index)`：**关闭双模式**。删除 `<uid>.nodes.yaml` 副本文件，并把 `variant_file` / `active_variant` 两个字段都显式清空为 `None`。若当前停在副本形态，关闭后 `active_file()` 自动回退到原配置文件，即"回到原配置（带规则）"。要求订阅已开启双模式。

**刷新分流机制（重要）**：双模式是**订阅配置自身**的属性，与"当前正在使用哪个订阅"（`current` / `profiles.current`）无关。命令层用 `profile_affects_runtime(&profiles, &index).await` 判断该订阅是否影响当前运行配置。判断范围包括三类：

1. 该订阅就是当前运行订阅（`current`）；
2. 该订阅是 `current` 的 merge / script / rules / proxies / groups 覆盖层；
3. **该订阅被某个启用中的端口代理选中**（`port_proxies[].subscriptionUid` / `subscriptionUids`）——这类订阅虽非 current，但会被 `read_port_proxy_subscription_configs()` 合成进内核 runtime 配置，形态变化必须重合成，否则节点页端口视图读到的 runtime 代理组仍是旧形态。

分流处理：

| 情况 | 处理 |
|---|---|
| `affects_runtime = true`（含端口代理选中的订阅） | `update_config_forced()` 强制重合成 + `refresh_clash()` 刷新内核 |
| `affects_runtime = false` | 不碰内核（避免误伤运行中的配置） |

**两个分支都会发 `notify_profile_changed(&index)`**：订阅列表据此刷新 `active_variant`、节点页缓存失效后按 `active_file()` 重新解析代理组。`refresh_clash` 事件只 revalidate runtime 类数据（getProxies 等），不含 getProfiles，所以不能替代 `notify_profile_changed`——两者缺一不可。

这条链路是多次踩坑后补上的：早期无条件刷新内核会误伤运行中的配置；后来只通知不重合成，导致"端口代理选中的订阅切换形态后，订阅页显示原配置、节点页端口视图却仍是默认规则组"。现在既按"是否进入内核"精确重合成，又统一发通知保证所有读取点同步。形态本身由 `set_active_variant()` 显式写回，只有切换命令/开启命令/订阅更新恢复三处会改，访问网站等运行时行为不会改变形态。

### 为什么切回原配置 / 关闭双模式曾会"卡死"：`patch!` 宏与 `None`

`patch_item` 依赖 `patch!` 宏按字段逐项覆盖，但它**无法把有值字段写回 `None`**（缺省字段会被跳过）。而"切回原配置"需要把 `active_variant` 从 `Some("copy")` 写回 `None`，"关闭双模式"更要把 `variant_file` 和 `active_variant` **两个字段都清空**。

解决办法是专用方法 `IProfiles::set_active_variant(uid, Option<String>)`：

```rust
pub async fn set_active_variant(&mut self, uid: &str, value: Option<String>) -> Result<()> {
    // 显式赋值，即使 value 为 None 也写回
    ...
    each.active_variant = value;
    ...
}
```

关闭双模式需要同时清空两个字段，用 `IProfiles::clear_dual_mode(uid)`——同样是显式赋值 `each.variant_file = None; each.active_variant = None;` 后 `save_file()`。

`switch_dual_mode()`、`disable_dual_mode()` 和订阅更新后的形态恢复都必须走这些专用方法，不能用 `patch_item`。这是本项目所有"需要把可选字段清空"场景的通用注意点。

### 订阅更新时如何保住用户选择

用户选的形态属于"主动选择"，订阅刷新/更新不应改变它。但 `perform_profile_update()` 会重写订阅 item，存在覆盖字段的风险。

`update_profile()` 的处理是**先记录、后恢复**：

1. 更新前记录 `(variant_file, active_variant)`；
2. 下载写回 + `refresh_variant_snapshot()` 重建副本之后，重新读取当前形态；
3. 若与记录不一致，用 `patch_item`（恢复 `variant_file`）+ `set_active_variant`（恢复 `active_variant`，可为 `None`）显式写回。

这样无论更新走哪条路径（正常 / Clash 代理 / 系统代理），用户选的形态都能保住。

### 节点页代理组为什么会跟着变：`notify_profile_changed`

节点页的代理组有两条完全不同的数据源：

| 订阅 | 代理组来源 |
|---|---|
| 当前使用的订阅 | 内核 runtime 代理组（`getProxies`） |
| 其他订阅（双模式订阅多数属于这种） | 前端读该订阅**当前形态文件**，套默认模板模拟解析 |

对非当前订阅，`switch_dual_mode()` 走的是"只发通知、不碰内核"分支。前端 `app-data-provider` 收到 `notify_profile_changed` 后 invalidate `getProfiles` → `profileItems` 更新 → `loadProfileGroups` 重新读 `active_file()` 并套模板 → 代理组随形态更新。这就是必须补发通知的原因：光改后端字段，节点页的缓存不会可靠失效。

### 前端

- 右键菜单（local / remote 共用同一份 `dualModeMenu`，避免本地配置开了关不掉）：自带规则、未开启双模式的主订阅显示「开启双模式」；**已开启双模式的订阅显示「关闭双模式」**。两者互斥，同一时刻只出现一个。
- 卡片标题行：**仅已开启双模式的订阅**显示两个反向箭头（`SwapHorizRounded`）切换按钮。鼠标悬停有 tooltip：当前是原配置时提示「切换到节点副本（默认规则）」，当前是副本时提示「切换到原配置（带规则）」。按钮在副本形态下高亮为 primary。
- 页内回调 `onDualModeChanged` 只做 `mutateProfiles()` 刷新订阅列表，**不主动碰内核**；内核刷新与否完全由上面的后端分流决定。
- 删除订阅时同时清理 `variant_file` 指向的副本；`get_all_active_files()` 把 `variant_file` 纳入保护集合，避免文件清理误删副本。

### 与"改类型 remote→local"的区别

改类型是单向的"断网固化"：切断更新源、规则原样保留、不能切回。双模式是两个配置并存：订阅类型与 URL 都不变，remote 照常更新，随时一键在"原规则体系"与"默认三态规则"之间来回切换。

### 相关文件

- `src-tauri/src/config/prfitem.rs`（`active_file` / `is_dual_mode` / `is_copy_active`）
- `src-tauri/src/config/profiles.rs`（`set_active_variant` / `clear_dual_mode` / `current_mapping` / `get_all_active_files`）
- `src-tauri/src/config/config.rs`（`read_profile_mapping`）
- `src-tauri/src/feat/profile.rs`（`profile_has_rules` / `build_nodes_snapshot` / `convert_to_dual_mode` / `switch_dual_mode` / `disable_dual_mode` / `refresh_variant_snapshot` / `update_profile` 形态保护）
- `src-tauri/src/cmd/profile.rs`（命令 + 刷新分流 + 通知）
- `src-tauri/src/cmd/save_profile.rs`（保存走 `active_file()`）
- `src/components/profile/profile-item.tsx`、`src/pages/profiles.tsx`（右键入口 + 卡片按钮）
- `src/pages/proxies.tsx`（节点页按形态解析代理组）
- `src/types/global.d.ts`、`src/locales/*/profiles.json`

## 23. 订阅 User-Agent 设置

### 背景：机场凭什么认出客户端

改 UA 之前先厘清"识别"这件事。机场侧（v2board / xboard 等面板，或其前置的 Cloudflare）主要靠三条独立通道判断客户端身份，UA 只是其中最容易改的一条：

| 阶段 | 暴露的信息 | 本项目位置 |
|---|---|---|
| 拉订阅 | `clash-ultra/vX` 明文 User-Agent | `utils/network.rs` |
| 拉订阅 | rustls 的 TLS 握手指纹（JA3/JA4）+ 固定 HTTP 头顺序 | `utils/network.rs build_client()` |
| 测速 / 延迟测试 | `Clash-Ultra-Speed-Test/1.0` / `Clash-Ultra-Delay-Test/1.0` | `feat/clash.rs` |
| 连节点 | Go `crypto/tls` 指纹（未设 `client-fingerprint` 时） | mihomo 内核 |

所以 UA 设置解决的是"明文自报家门"这一项；TLS/HTTP 指纹不是 UA 能覆盖的（见文末边界）。

### 核心机制：UA 优先级链

默认 UA 是 `"clash-ultra/v{}"`，版本号来自 `env!("CARGO_PKG_VERSION")`（`Cargo.toml`，编译期写死）。它会明文出现在每一次订阅请求里。

新增的 `subscription_user_agent` 让全局 UA 可配置，最终生效值按**三级优先级**决定（`utils/network.rs`，构造请求头处）：

```rust
let global_ua = Config::app_config().await.data_arc()
    .subscription_user_agent.clone()
    .filter(|ua| !ua.trim().is_empty());

let effective_ua = user_agent                       // ① 订阅级 UA（编辑订阅单独设置）
    .filter(|ua| !ua.trim().is_empty())
    .or(global_ua)                                  // ② 全局 UA（本次新增的设置项）
    .unwrap_or_else(|| default_ua);                  // ③ 默认 clash-ultra/vX
```

几个原理性要点：

- **订阅级优先于全局**：某个订阅在编辑页单独填过 UA，仍以它为准；全局设置只作为 fallback，不会覆盖订阅级配置。
- **空串 = 未设置**：`.filter(|ua| !ua.trim().is_empty())` 把空白当作未设置，因此"恢复默认"的实现就是把该项清空（写空串），而非写死默认字符串。
- **编译期默认值**：③ 级不落盘，始终用当前版本号的 `env!` 值，所以升级版本后默认 UA 自动跟着变。
- **该 UA 只用于拉订阅**：`build_headers()` 产物进入 `build_client()`，作用于订阅下载请求；内核连节点、测速请求各有自己的 UA，不在本设置范围内。

实现上有一处 Rust 细节：不能在 `or_else` 闭包里 `await`，所以全局配置是**先同步取出 `global_ua`，再用 `or(global_ua)` 组合**。

### 配置存取

- 后端字段：`IVerge.subscription_user_agent: Option<String>`，位于 `config/app_config.rs`；在 `patch_verge()` 里用 `patch!(subscription_user_agent)` 注册，因此前端 `patchVerge({ subscription_user_agent })` 即可保存并落盘。
- 前端类型：`IVergeConfig.subscription_user_agent?: string`（`src/types/global.d.ts`）。
- 保存链路与项目其他应用配置一致：`patchVerge` → 后端 `patch_verge` → `patch!` 写字段 → 配置持久化。

### 前端交互

入口在「设置 → Clash Ultra 高级设置 → 订阅 User-Agent」（「当前配置」下方）。对话框 `components/setting/mods/user-agent-viewer.tsx`：

- **分组下拉框**内置预设：
  - Clash Ultra（默认 / 清空）
  - Clash（Verge Rev、for Windows、for Android、Meta for Android、ClashX、Meta/mihomo）
  - V2Ray（v2rayNG、v2rayN、V2rayU）
  - sing-box（桌面、Android）
  - Browser（Chrome / Firefox / Safari / Edge 的 Win / macOS / Android / iOS）
  - Other（Shadowrocket、Stash）
  - 自定义
- **可编辑文本框**：选预设自动填入对应 UA；手动编辑则把下拉切到"自定义"；重新打开时若当前值匹配某预设会自动选中，否则显示"自定义"。
- **恢复默认**：清空文本框（写空串），回到 ③ 级默认值。
- 预设里的版本号是有代表性的固定值，需要别的版本直接在文本框改。
- 多语言：13 个语言的 `settings.json` 在 `modals.userAgent` 下新增 `defaultOption` / `customOption` / `customGroup` 等文案，并用 `scripts/generate-i18n-keys.mjs` 重新生成 i18n 类型。

### 边界与后续

UA 只是一层"弱指纹"，且是可伪造的字符串。如果把 UA 换成 Chrome，但握手仍是 rustls 的 JA3/JA4、HTTP/2 SETTINGS 仍是 reqwest 默认序列，Cloudflare 一类前置仍然能识别为"非浏览器客户端"。

若后续需要更彻底的伪装，方向是给订阅请求加浏览器式 TLS/HTTP2 指纹（如切换 TLS 后端或用 utls 类库控制 ClientHello），但这属于 HTTP 客户端层改造，与 UA 配置相互独立。

### 相关文件

- `src-tauri/src/config/app_config.rs`（`subscription_user_agent` 字段 + `patch_verge`）
- `src-tauri/src/utils/network.rs`（UA 优先级链 + `build_client`）
- `src/types/global.d.ts`
- `src/components/setting/mods/user-agent-viewer.tsx`
- `src/components/setting/setting-app-advanced.tsx`（入口）
- `src/locales/*/settings.json`

## 24. 默认规则模板内置 DNS 配置

导入的 `local` 配置和**不带规则的 `remote` 订阅**本身没有 `dns:` 段。为了让这类订阅在「DNS 覆写」开关未打开时也有一份完整、可控的 DNS 配置，内置默认规则模板自带了一份 DNS 配置，并与 DNS 覆写（`dns_config.yaml`）的 `dns` 段保持一致。

### 背景与问题

DNS 在本项目有两条来源：

| 来源 | 配置位置 | 生效条件 |
| --- | --- | --- |
| 订阅自带 DNS | 订阅 YAML 的 `dns:` 段 | 订阅文件本身带 dns |
| DNS 覆写 | `dns_config.yaml` 的 `dns` 段 | 「设置 → Clash」的 `enable_dns_settings` 开关打开 |

纯节点 local 配置和无规则 remote 订阅两条都没有：既不带 dns，覆写开关也可能没开，导致运行时配置完全没有 dns 段，DNS 解析全靠内核默认值兜底——不可控。修复方式是把 DNS 配置作为**模板的一部分**随默认规则模板一起注入。

### 机制与优先级

内置 DNS 配置（fake-ip 模式，含 `nameserver` / `proxy-server-nameserver` / `fallback-filter` 等）以共享常量的形式存在于前后端两份内置模板中：

- 前端：`src/utils/default-rule-template.ts` 的 `BUILTIN_DNS_CONFIG`，被 6 个导出模板通过 `${BUILTIN_DNS_CONFIG}` 插值引用（模板编辑器看到的预设即含 dns）。
- 后端：`src-tauri/src/utils/subscription.rs` 的 `DEFAULT_RULE_TEMPLATE` 与 `UNIVERSAL_RECOMMENDED_RULE_TEMPLATE` 两个常量内联同一份 dns 段。

注入发生在 `ensure_default_rule_template_with_template()`（无规则订阅套用默认模板的入口）。三层优先级从高到低：

1. **DNS 覆写开关**（最高）：`enhance/mod.rs` 的 `apply_dns_settings()` 在合成末期执行，开关打开时用 `dns_config.yaml` **强制 `insert` 覆盖** dns。
2. **订阅自带 dns**：模板合并走 `merge_default_rule_template()` 的 `config.entry(key).or_insert(value)`，已有 dns 则保留，不被模板覆盖。
3. **内置 dns 兜底**（最低）：`ensure_builtin_dns()` 从内置推荐模板解析出 dns 段，在套模板后若配置仍无 dns 则补入。

`ensure_builtin_dns()` 这一层专门解决**老用户升级**：已持久化的 `default_rule_template` 是一份旧模板快照（不带 dns），增强时优先用它而非代码里的新模板常量，光更新内置模板常量对老配置无效。兜底层不挑模板来源，内置常量、旧快照、自定义模板都能补齐 dns。

**作用范围**：只对无规则订阅（以及剪贴板导入的占位单组配置，见第 22 章）生效。自带 `rules` 的订阅在 `ensure_default_rule_template_with_template()` 里提前返回，不会被注入 dns，尊重其原有配置。

### 关键代码

| 文件 | 作用 |
| --- | --- |
| `src/utils/default-rule-template.ts` | 前端 6 个内置模板统一插值 `BUILTIN_DNS_CONFIG`，模板编辑器可见 |
| `src-tauri/src/utils/subscription.rs` | 后端两个模板常量内联 dns；`ensure_builtin_dns()` 兜底；4 个相关单元测试 |
| `src-tauri/src/enhance/mod.rs` | `apply_dns_settings()` 在末期强制覆盖，保证 DNS 覆写开关优先级最高 |

### 验证要点

- 剪贴板导入多节点 → 节点页 5 个默认代理组，且运行时配置 `clash-ultra.yaml` 含 `dns:` 段（fake-ip）。
- 老用户配置（保存的旧模板快照无 dns）重新合成后同样补上 dns。
- 订阅自带 dns 时，模板不覆盖其 dns。
- 打开 DNS 覆写开关后，dns 被 `dns_config.yaml` 内容覆盖。
- 单元测试：`cargo test --no-default-features --features ultra-dev subscription::tests`（含 `builtin_templates_contain_dns_config`、`pure_node_profile_gets_dns_with_default_template`、`placeholder_clipboard_profile_gets_dns_with_default_template`、`stale_template_snapshot_still_gets_dns`）。

## 25. 单独添加协议节点（待开发）

> **状态：待开发。** 本章先记录现状与拟议方案，功能实现后需补充实际入口、交互与机制说明。

### 目标

提供一个**手动添加单个节点**的入口：选择协议、填写参数、保存后把节点并入指定订阅配置，而不是只能靠剪贴板批量导入或手工改 YAML。

### 现状

目前**没有**手动表单式的"添加节点"功能，只有两条间接路径：

1. **剪贴板导入节点**（订阅页「从剪贴板导入节点」按钮）
   - 支持单行/多行节点 URI、Base64、完整 YAML、订阅链接。
   - 解析后是**新建一个独立的 local 配置**（`buildClipboardProfileYaml()` → `createProfile()`），自动加入启用池并切换到新配置；不是往已有订阅里追加节点。
   - 代码位置：`src/pages/profiles.tsx`、`src/utils/uri-parser/*`。
2. **编辑配置页直接改 YAML**：`src/components/profile/editor-viewer.tsx` 手工往 `proxies:` 写节点，无表单辅助。

### 可复用基础

- `src/utils/uri-parser/` 已实现 13 种协议的 URI 解析，可直接复用做"URI 粘贴即解析"或作为表单生成的 URI 反向校验：
  `ss`、`ssr`、`vmess`、`vless`、`trojan`、`anytls`、`hysteria`/`hy`、`hysteria2`/`hy2`、`tuic`、`wireguard`/`wg`、`http`/`https`、`socks5`/`socks`。
- `src/pages/profiles.tsx` 的 `buildClipboardProfileYaml()` / `parseClipboardProxyNodes()` 可复用为节点序列化逻辑。
- 配置保存走 `createProfile` / `patchProfile`，落盘由后端处理。

### 待定设计点

开发前需明确以下几点（当前尚未决策）：

- **入口位置**：节点页（按订阅 tab 添加）还是订阅页卡片右键菜单。
- **目标配置**：加入当前订阅、指定订阅，还是允许选择；双模式订阅下写入哪个形态文件（原配置 / `active_file()` 当前形态 / 两者同步）。
- **是否支持编辑/删除已有节点**：只做新增，还是做成完整的节点 CRUD。
- **参数表单范围**：每种协议需要哪些字段（地址、端口、密码、UUID、TLS、传输层、obfs、Reality 参数等），是否提供"高级参数"折叠区。
- **与运行时关系**：添加后是否需要重合成内核 + 刷新，是否沿用双模式章节的 `profile_affects_runtime` 分流规则。
- **多语言**：13 个语言的表单标签与提示文案。

### 开发后需补充

- 实际入口与交互流程。
- 数据写入路径（前端序列化 → 后端命令 → 落盘文件）。
- 刷新/通知机制。
- 相关文件清单与验收要点。


---

## 26. 未绑定订阅的节点预设

### 背景

端口代理模式下，节点页只为"被启用端口代理引用的订阅"显示端口视图，其余启用订阅显示普通订阅视图。这些普通订阅的配置没有加载进内核运行时，因此曾经被设为只读，无法选择节点。为了让用户能提前为这些订阅选好出口，新增"预设节点"能力：点击只记录到订阅自身，等该订阅被激活或绑定到端口代理时再生效。

### 存储与数据流

复用已有字段 **不做 schema 变更**：每个 `PrfItem.selected`（`{ name, now }[]`）本来就是"该订阅 select 组的选择"。前端 `patchProfile(uid, { selected })` 写入任意订阅，后端 `patch_item()` 的 `patch!(each, item, selected)` 落盘。

三种落地场景：

| 场景 | 数据来源 | 选择写入 | 生效路径 |
| --- | --- | --- | --- |
| 当前订阅 / 单个订阅 | 内核运行组 | `persistSelection()` → `current.selected` + 内核 API | 实时；重启由 `restore_current_profile_selected_now()` 静态注入 now |
| 端口代理视图 | 端口级运行组 | `port_proxies[].selected`（端口级组名） | `merge_port_scoped_proxy_groups()` 注入端口组 now |
| 未绑定端口代理的普通订阅 | 订阅文件静态解析 | `profile.selected`（原始组名） | 激活为当前订阅走上面的注入；被端口代理绑定时由订阅预设兜底注入 |

### 后端改动（`config/config.rs`）

- `apply_port_proxies()`：为每个端口代理分别计算两份 selected map：
  - `item_selected_map`：端口代理自己的 `selected`（端口级组名），优先级最高；
  - `subscription_selected_map`：绑定订阅的 `profile.selected`（原始组名/节点名），当端口代理没有独立选择时作为兜底；订阅自身也没有时再退回原 `fallback_selected_map`（当前订阅）。
- `merge_port_scoped_proxy_groups()` / `merge_port_scoped_proxy_group_sequence()` 增加 `subscription_selected_map` 参数。
- `restore_port_scoped_group_now()` 改为返回 `bool`，表示是否命中写入；未命中时用 `subscription_selected_map` 按**原始组名**查预设，并把节点名经 `name_map` 映射到订阅级名称后再校验写入。
- 端口组合并时保留 `raw_name`（从 borrow 改为 owned `String`），因为注入预设需要在改写组名之后继续用它查表。

注意：当前订阅激活路径的 `restore_current_profile_selected_now()` 无需改动——预设存的组名就是原始组名，运行时顶层组名也是原始名，直接匹配。

### 前端改动

- `src/pages/proxies.tsx`：
  - 新增 `presetModeActiveView`：非当前订阅、未绑定端口代理的 `profile` 视图判定。
  - `loadProfileGroups()` 返回前调用 `applySelectedToStaticGroups()`，把该订阅 `selected` 应用到静态组的 `now`，仅处理 select 组、且节点仍在组内。
  - 新增 `handlePresetProxySelected()`：`patchProfile(uid, { selected })` + `queryClient.setQueryData(['getProfiles'])` 同步缓存 + 本地即时更新 `profileGroupsMap`，不调用内核 API。
  - `ProxyGroups` 传 `presetMode` / `onProxySelected`，这类视图不再 `readOnly`。
- `src/components/proxy/proxy-groups.tsx`：
  - 新增 `presetMode` prop；`handleChangeProxy()` 在预设模式下跳过 `handleProxyGroupChange()`（内核 API），只触发 `onProxySelected`。
  - 预设模式放宽可选组类型：静态组 type 是 YAML 的小写 `select` / `url-test` / `fallback`，运行时组是大写 `Selector` / `URLTest` / `Fallback`。

### 验收要点

- 端口代理模式下，未被端口代理引用的订阅 Tab 可点选节点；选择后重新进入该 Tab 仍显示选中态。
- 该订阅激活为当前订阅后，select 组的节点为预设值。
- 该订阅被绑定到端口代理后，端口视图的对应组继承预设节点（端口代理自身若已有独立选择，仍以端口代理为准）。
