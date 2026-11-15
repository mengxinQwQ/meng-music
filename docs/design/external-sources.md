# 外部音源（网易云 / QQ 音乐）与 B站自动匹配

状态：设计稿，分阶段实施。

## 目标

1. 支持粘贴网易云、QQ 音乐歌单链接，导入曲目元数据（歌名、歌手、专辑、封面、时长）。
2. 播放时按以下顺序取流：
   - 若曲目已有 B站匹配（bvid），优先走现有 B站播放链路（VIP 曲目大多能在 B站找到音源）；
   - 否则尝试平台的**匿名**直链：能取到就播，取不到标记「需要会员 / 不可用」。
3. 导入时自动做 B站匹配，并用置信度分层；支持人工改匹配。

本版本**不做登录**：不保存任何平台 cookie，不接入账号身份。

## 不做

- 不接入第三方解析站、盗链音源库或 cookie 池；
- 不实现绕过付费 / DRM 的逻辑；
- 不把用户 cookie 写进日志、快照、备份或跨窗消息。

## 数据模型

现有 `LibraryEntry` 只有 `video` / `collection` 两种。新增第三种：

```ts
type ExternalSource = "netease" | "qq";

interface ExternalTrack {
  source: ExternalSource;
  songId: string;
  title: string;
  artists: string[];
  album: string | null;
  thumbnailUrl: string | null;
  durationSeconds: number;
  /** B站自动/人工匹配结果，没有则为 null */
  bvid: string | null;
  matchConfidence: number | null;
  matchManual: boolean;
}
```

- 歌单/收藏文件：`entries` 里出现 `kind: "external"` 时，`version` 升到 3；
  读取时兼容 v1/v2（无 external），写 v1/v2 的旧格式不受影响；备份导出沿用现有 zip，
  导入时 v3 走新的 `decode_entries` 分支。
- 播放队列条目：`PlaybackQueueEntry` 增加可选 `external: ExternalTrack`；
  队列持久化仍是 v1/v2 结构，含 external 时升到 v3（与资料库一致）。

## 播放链路

```
prepare_audio(bvid, cid)                 // 现有：B站
prepare_external_audio(source, songId, bvid?)   // 新增
  ├─ bvid 存在 → 复用 resolve_bilibili_audio_cancellable
  └─ 否则 → sources::resolve(source, songId) → 直链 + 元数据
```

- 直链同样经过本地 Axum 代理（域名白名单 + Range + Referer 按平台设置）。
- 取流失败（VIP/版权/接口变更）返回结构化错误：`needs_login` / `vip_required` / `unavailable`，
  前端展示对应文案，不自动重试到第三方解析。

## 平台接口（匿名可用部分）

| 平台 | 歌单 | 直链（匿名） |
|---|---|---|
| 网易云 | `GET https://music.163.com/api/playlist/detail?id={id}&n=1000` | `GET https://music.163.com/song/media/outer/url?id={id}.mp3`（免费曲目 302 到音频；VIP 曲目多半失败） |
| QQ 音乐 | `GET https://c.y.qq.com/qzone/fcg-bin/fcg_ucc_getcdinfo_byids_cp.fcg?disstid={id}&type=1&json=1` | 需要 `vkey`（`musicu.fcg`），匿名基本取不到；这类曲目走 B站匹配兜底 |

链接解析：
- 网易云：`music.163.com/#/playlist?id=xxx`、`music.163.com/playlist?id=xxx`、`y.music.163.com/m/playlist?id=xxx`；
- QQ：`y.qq.com/n/ryqq/playlist/xxxx`、`i.y.qq.com/n2/m/share/details/taoge.html?id=xxxx`。

## 关于登录

- 本版本不保存任何平台 cookie；所有请求均为游客身份。
- 相邻请求限速 ≥300ms，失败最多重试 1 次。
- 取不到音频的曲目显示「需要会员 / 不可用」，并提示尝试 B站匹配。

## B站自动匹配（改进版）

搜索：`title + ' ' + artists`，`tids` 限定音乐区，`page=1`，游客身份（不使用用户 cookie 影响结果）。

候选评分（0–1）：

1. **标题相似度**（权重 0.45）
   - 归一化：全角转半角、小写、去 emoji；
   - 去掉括号/方头括号内的标签（`【】()（）[]`）与常见噪声词（官方、高音质、完整版、无损、MV、纯音乐、动态歌词、附歌词…）；
   - 计算 LCS 归一化相似度；包含关系额外加分。
2. **歌手相似度**（权重 0.3）
   - 歌手按 `/ & 、 ,` 拆分，逐个在视频标题/UP 主中查找；
   - 命中主歌手 +0.6，其余每命中一个 +0.1，上限 1。
3. **时长**（权重 0.25）
   - 高斯：`exp(-(diff^2)/(2*12^2))`；
   - `diff > 20s` 直接淘汰（与 BBPlayer 的 20s 过滤一致，作为硬门槛）。
4. **分区/内容惩罚**
   - 非音乐区 -0.15；合集/多 P（`page_count > 1` 或标题含「合集/完整版合集」）-0.1；播放量过低（<100）-0.05。

阈值：`score >= 0.62` 才自动采用；`0.45–0.62` 标记「低置信」但保留候选供人工确认；低于 0.45 视为未匹配。

与 BBPlayer 的差异：

- BBPlayer 的「简单版」取第一个时长差 ≤20s 的结果，容易被封面/翻唱/合集带偏；
- 它的评分版只做 LCS + 高斯 + 分区加成，没有歌手维度、没有噪声词清洗、没有低置信分层；
- 本方案补上歌手匹配、标题清洗、多 P/合集惩罚、置信度分层与人工覆盖。

匹配结果会缓存（`external-matches.json`，按 bvid 存记录、按 `source + songId` 查命中），重新导入同一歌单不重复搜索；人工改匹配会标记 `matchManual`，后续不再自动覆盖。

### 节流、缓存与音源策略（2026-11-01）

- **节流**：`sources/throttle.rs` 的 `MatchQueue` 串行化全部外部匹配，最小间隔 1.2s；遇 `412/-412` 指数退避 2.4s → 4.8s → 9.6s（上限），成功后回到 1.2s。此前导入是「一首接一首直接搜」，约 15 首后触发 B 站 IP 级风控，表现为「匹配十几首后连接失败、隔十几首又能匹配」。
- **减少请求**：第一轮（歌名 + 歌手）已经是高置信时不再补搜纯歌名，请求数大约减半。
- **缓存**：`match_external_track` 增加可选 `source`/`songId`/`useCache`；带缓存开关时先查 `external-matches.json`，命中直接返回上次结果（不再发请求）。后端在每次匹配成功时写入缓存（含 B站标题/UP 主/封面/置信度），前端后续的 `remember_external_matches` 不会覆盖这些字段。
- **音源策略**：导入弹窗二选一。
  - 「用网易云音源（推荐）」：网易云**匿名可播放**的曲目（`privileges[].pl > 0`，缺失时按 `fee` 为 0/8 兜底）直接以 `netease:<id>` 入库，**不请求 B站**；其余（`fee` 1/4、`pl = 0`）才去匹配 B站，匹配不到再探测直链，仍失败则进入手动匹配。
  - 「匹配到 B站」：逐首匹配（原行为）。
  - `fee` / `privileges` 都来自导入时本来就在调的 `playlist/detail`，不额外增加请求。实测：`fee: 8` 的曲目 `outer/url` 会 302 到 `*.music.126.net`（可播），`fee: 1` 会 302 回 `music.163.com`（不可播）。
- **顺序**：后端 `add_to_playlist` 把新歌插到歌单最前面，因此手动匹配保存按「倒序写入」，让先选中的歌最终排在最上面。
- **QQ**：仍只抓元数据。匿名 `musicu.fcg` 实测 `purl` 为空（`result 104003`），不实现取流。

## 实施阶段

- **P1（后端基础）**：已完成：类型、链接解析、歌单抓取、匹配算法与单测。
- **P2（导入）**：已完成：导入弹窗、逐首匹配、末尾汇总与未匹配手动窗口（未改动资料库 schema）。
- **P3（播放）**：部分完成：网易云免费曲目以 `netease:<id>` 合成条目导入，`prepare_external_audio` 走本地代理；QQ 匿名无直链，仍以 B站匹配为主。
- **P4（打磨）**：进行中：节流/退避、匹配缓存、音源策略已完成；人工改匹配、低置信提示、失败重试仍待做。

不做登录：用户如果遇到「需要会员」的曲目，优先看 B站是否已自动匹配；匹配不到就标记不可用。
