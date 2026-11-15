//! B站自动匹配评分。
//!
//! 与参考实现（BBPlayer）相比的改动：
//! - 标题先去标签/噪声词再比较，避免「【4K】」「官方MV」干扰；
//! - 增加歌手维度（标题或 UP 主命中），不再只看标题与时长；
//! - 对非音乐区、多 P/合集、低播放量做惩罚；
//! - 输出置信度并分成「自动采用 / 低置信待确认 / 不匹配」三档。

#[derive(Clone, Debug)]
pub(crate) struct Candidate {
    pub bvid: String,
    pub title: String,
    pub uploader: String,
    pub duration_seconds: u64,
    pub tid: u32,
    pub page_count: u32,
    pub play_count: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MatchQuality {
    /// 自动采用。
    High,
    /// 保留候选，等待人工确认。
    Low,
    /// 视为未匹配。
    None,
}

#[derive(Clone, Debug)]
pub(crate) struct MatchChoice {
    pub bvid: String,
    pub confidence: f64,
    pub quality: MatchQuality,
}

/// 时长差超过该值直接淘汰（与参考实现的 20s 过滤一致）。
pub(crate) const DURATION_TOLERANCE_SECONDS: u64 = 20;
/// 自动采用的置信度阈值。
pub(crate) const ACCEPT_THRESHOLD: f64 = 0.62;
/// 低于该值视为未匹配。
pub(crate) const LOW_CONFIDENCE_THRESHOLD: f64 = 0.45;

/// 置信度对应的档次；纯函数，供缓存命中时还原。
pub(crate) fn quality_for(confidence: f64) -> MatchQuality {
    if confidence >= ACCEPT_THRESHOLD {
        MatchQuality::High
    } else if confidence >= LOW_CONFIDENCE_THRESHOLD {
        MatchQuality::Low
    } else {
        MatchQuality::None
    }
}

/// 按分数从高到低排序；音频校验只处理前几名。
pub(crate) fn rank_candidates(
    candidates: &[Candidate],
    title: &str,
    artists: &[String],
    duration_seconds: u64,
) -> Vec<(String, f64)> {
    let mut scored: Vec<(String, f64)> = candidates
        .iter()
        .filter_map(|candidate| {
            score_candidate(candidate, title, artists, duration_seconds)
                .map(|score| (candidate.bvid.clone(), score))
        })
        .collect();
    scored.sort_by(|left, right| right.1.total_cmp(&left.1));
    scored
}

const DURATION_SIGMA: f64 = 12.0;
/// 虚拟歌姬 / 虚拟歌手：命中时优先。
const VIRTUAL_SINGERS: &[&str] = &[
    "洛天依",
    "乐正绫",
    "乐正龙牙",
    "言和",
    "诗岸",
    "星尘",
    "心华",
    "徵羽摩柯",
    "墨清弦",
    "赤羽",
    "苍穹",
    "海伊",
    "夜永",
    "初音未来",
    "初音",
    "镜音",
    "巡音",
    "gumi",
    "重音",
    "vocaloid",
    "v家",
    "vsinger",
];
/// 变体标记：翻唱、AI 版、改编等，命中时扣分。
const VARIANT_TOKENS: &[&str] = &[
    "翻唱",
    "cover",
    "翻自",
    "改编",
    "伴奏",
    "纯音乐",
    "钢琴",
    "吉他",
    "remix",
    "dj",
    "加速",
    "慢速",
    "loop",
    "循环",
    "片段",
    "试听",
    "ver",
    "ver.",
    "版本",
];
const MUSIC_ZONE_IDS: &[u32] = &[3, 28, 29, 30, 31, 59, 116, 130];
const NOISE_TOKENS: &[&str] = &[
    "官方",
    "高音质",
    "无损",
    "完整版",
    "纯音乐",
    "动态歌词",
    "附歌词",
    "歌词版",
    "高清",
    "现场版",
    "翻唱",
    "伴奏",
    "合集",
    "串烧",
    "音乐现场",
    "mv",
    "cover",
    "remix",
    "dj",
];

fn full_width_to_ascii(c: char) -> char {
    match c as u32 {
        0x3000 => ' ',
        0xFF01..=0xFF5E => char::from_u32(c as u32 - 0xFEE0).unwrap_or(c),
        _ => c,
    }
}

fn is_cjk(c: char) -> bool {
    matches!(c as u32, 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF)
}

/// 去掉括号里的修饰内容，例如「【4K】」「（官方MV）」「[完整版]」。
fn strip_brackets(text: &str) -> String {
    let mut output = String::with_capacity(text.len());
    let mut depth = 0usize;
    for c in text.chars() {
        match c {
            '【' | '（' | '(' | '[' | '〔' | '{' => depth += 1,
            '】' | '）' | ')' | ']' | '〕' | '}' => depth = depth.saturating_sub(1),
            _ if depth == 0 => output.push(c),
            _ => {}
        }
    }
    output
}

fn strip_noise(text: &str) -> String {
    let mut output = text.to_owned();
    let lower = text.to_lowercase();
    for token in NOISE_TOKENS {
        if lower.contains(&token.to_lowercase()) {
            output = output.replace(token, "").replace(&token.to_uppercase(), "");
        }
    }
    output
}

/// 归一化：全角转半角、小写、仅保留字母数字与汉字。
pub(crate) fn normalize(text: &str) -> String {
    text.chars()
        .map(full_width_to_ascii)
        .flat_map(|c| c.to_lowercase())
        .filter(|c| c.is_alphanumeric() || is_cjk(*c))
        .collect()
}

fn clean_title(text: &str) -> String {
    let stripped = strip_noise(&strip_brackets(text));
    let trimmed = stripped
        .trim()
        .trim_end_matches(['版', '-', '—', '_', ' '])
        .to_owned();
    normalize(&trimmed)
}

fn lcs_len(a: &[char], b: &[char]) -> usize {
    if a.is_empty() || b.is_empty() {
        return 0;
    }
    let mut previous = vec![0usize; b.len() + 1];
    let mut current = vec![0usize; b.len() + 1];
    for left in a {
        for (index, right) in b.iter().enumerate() {
            current[index + 1] = if left == right {
                previous[index] + 1
            } else {
                previous[index + 1].max(current[index])
            };
        }
        std::mem::swap(&mut previous, &mut current);
        current.fill(0);
    }
    previous[b.len()]
}

/// 标题相似度：LCS / 较长串长度；包含关系按长度比例给较高分。
pub(crate) fn title_similarity(candidate: &str, target: &str) -> f64 {
    let a: Vec<char> = clean_title(candidate).chars().collect();
    let b: Vec<char> = clean_title(target).chars().collect();
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    let base = lcs_len(&a, &b) as f64 / a.len().max(b.len()) as f64;
    let joined: String = a.iter().collect();
    let other: String = b.iter().collect();
    if joined.contains(&other) || other.contains(&joined) {
        base.max(0.9)
    } else {
        base
    }
}

/// 歌手相似度：主歌手出现在 UP 主（官方账号）得 0.7，只出现在标题得 0.45；
/// 其余每个歌手 0.1，上限 1。
pub(crate) fn artist_similarity(artists: &[String], title: &str, uploader: &str) -> f64 {
    if artists.is_empty() {
        return 0.5;
    }
    let title = normalize(title);
    let uploader = normalize(uploader);
    let mut score: f64 = 0.0;
    for (index, artist) in artists.iter().enumerate() {
        let name = normalize(artist);
        if name.is_empty() {
            continue;
        }
        if index == 0 {
            if uploader.contains(&name) {
                score += 0.7;
            } else if title.contains(&name) {
                score += 0.45;
            }
        } else if title.contains(&name) || uploader.contains(&name) {
            score += 0.1;
        }
    }
    score.min(1.0)
}

fn contains_token(haystack: &str, token: &str) -> bool {
    if token.chars().all(|c| c.is_ascii_alphabetic()) {
        // 英文标记按词边界匹配，避免 "ai" 命中 "said"。
        let mut start = 0;
        while let Some(index) = haystack[start..].find(token) {
            let begin = start + index;
            let end = begin + token.len();
            let before_ok = begin == 0 || !haystack.as_bytes()[begin - 1].is_ascii_alphanumeric();
            let after_ok =
                end >= haystack.len() || !haystack.as_bytes()[end].is_ascii_alphanumeric();
            if before_ok && after_ok {
                return true;
            }
            start = end;
        }
        false
    } else {
        haystack.contains(token)
    }
}

fn variant_penalty(title: &str, uploader: &str) -> f64 {
    let title = title.to_lowercase();
    let uploader = uploader.to_lowercase();
    let mut penalty = 0.0;
    if VARIANT_TOKENS
        .iter()
        .any(|token| contains_token(&title, token))
    {
        penalty += 0.25;
    }
    if ["翻唱", "cover", "翻调"]
        .iter()
        .any(|token| uploader.contains(token))
    {
        penalty += 0.10;
    }
    penalty
}

fn popularity_score(play_count: Option<u64>) -> f64 {
    let plays = play_count.unwrap_or(0) as f64;
    (plays.ln_1p() / 7.0f64.ln()).clamp(0.0, 1.0)
}

fn is_virtual(name: &str) -> bool {
    let name = name.to_lowercase();
    VIRTUAL_SINGERS.iter().any(|token| name.contains(token))
}

fn virtual_bonus(artists: &[String], title: &str, uploader: &str) -> bool {
    let hay = title.to_lowercase();
    let _ = uploader;
    // 外部歌单的 artist 可能为空；此时只要候选标题里带虚拟歌姬也算命中。
    // UP 主名里带 vocaloid 的社区账号不算歌手，只看标题。
    if !artists.iter().any(|artist| is_virtual(artist)) && !is_virtual(&hay) {
        return false;
    }
    is_virtual(&hay) || hay.contains("原创") || hay.contains("初投稿")
}

fn original_bonus(title: &str, uploader: &str) -> bool {
    let hay = format!("{title}{uploader}");
    // 「本家」是作者上传的原版；角色曲 / 印象曲 / 生贺曲与原创同属官方或同人企划曲，给同样的加成。
    hay.contains("原创")
        || hay.contains("本家")
        || hay.contains("初投稿")
        || hay.contains("角色曲")
        || hay.contains("印象曲")
        || hay.contains("生贺曲")
}

/// 翻调版本通常不是用户要的原曲：明确扣分，避免压过本家/原创。
fn cover_tuning_penalty(title: &str) -> bool {
    title.to_lowercase().contains("翻调")
}

fn official_bonus(artists: &[String], uploader: &str) -> f64 {
    let uploader = normalize(uploader);
    if uploader.is_empty() {
        return 0.0;
    }
    let primary = artists
        .first()
        .map(|artist| normalize(artist))
        .unwrap_or_default();
    if !primary.is_empty() && uploader.contains(&primary) {
        return 0.10;
    }
    0.0
}

fn duration_score(difference: u64) -> f64 {
    let value = difference as f64;
    (-(value * value) / (2.0 * DURATION_SIGMA * DURATION_SIGMA)).exp()
}

fn looks_like_collection(title: &str) -> bool {
    let title = title.to_lowercase();
    ["合集", "完整版", "串烧", "歌单", "playlist"]
        .iter()
        .any(|token| title.contains(token))
}

/// 计算单个候选的分数；时长差超限返回 `None`。
pub(crate) fn score_candidate(
    candidate: &Candidate,
    title: &str,
    artists: &[String],
    duration_seconds: u64,
) -> Option<f64> {
    let difference = candidate.duration_seconds.abs_diff(duration_seconds);
    if difference > DURATION_TOLERANCE_SECONDS {
        return None;
    }
    let artist = artist_similarity(artists, &candidate.title, &candidate.uploader);
    let title_score = title_similarity(&candidate.title, title);
    // 歌名必须基本对得上，避免同一 UP 主/同一歌手的其他歌被选中。
    if title_score < 0.25 {
        return None;
    }
    let mut score = 0.55 * title_score
        + 0.20 * artist
        + 0.15 * duration_score(difference)
        + 0.10 * popularity_score(candidate.play_count);
    if candidate.uploader.trim_end().to_lowercase().ends_with('p') {
        score += 0.10;
    }
    if contains_token(&candidate.title.to_lowercase(), "feat") {
        score += 0.05;
    }
    if virtual_bonus(artists, &candidate.title, &candidate.uploader) {
        score += 0.16;
    }
    if original_bonus(&candidate.title, &candidate.uploader) {
        score += 0.08;
    }
    if is_virtual(&candidate.title.to_lowercase()) && title_score >= 0.5 {
        score += 0.10;
    }
    if !MUSIC_ZONE_IDS.contains(&candidate.tid) {
        score -= 0.15;
    }
    if candidate.page_count > 1 || looks_like_collection(&candidate.title) {
        score -= 0.10;
    }
    if candidate.play_count.unwrap_or(0) < 100 {
        score -= 0.05;
    }
    score -= variant_penalty(&candidate.title, &candidate.uploader);
    score += official_bonus(artists, &candidate.uploader);
    Some(score.clamp(0.0, 1.0))
}

pub(crate) fn quality(confidence: f64) -> MatchQuality {
    if confidence >= ACCEPT_THRESHOLD {
        MatchQuality::High
    } else if confidence >= LOW_CONFIDENCE_THRESHOLD {
        MatchQuality::Low
    } else {
        MatchQuality::None
    }
}

/// 在候选中选最高分；低于低置信阈值返回 `None`。
pub(crate) fn pick_best(
    candidates: &[Candidate],
    title: &str,
    artists: &[String],
    duration_seconds: u64,
) -> Option<MatchChoice> {
    candidates
        .iter()
        .filter_map(|candidate| {
            score_candidate(candidate, title, artists, duration_seconds)
                .map(|score| (candidate, score))
        })
        .max_by(|left, right| {
            left.1.total_cmp(&right.1).then_with(|| {
                left.0
                    .play_count
                    .unwrap_or(0)
                    .cmp(&right.0.play_count.unwrap_or(0))
            })
        })
        .filter(|(_, score)| quality(*score) != MatchQuality::None)
        .map(|(candidate, score)| MatchChoice {
            bvid: candidate.bvid.clone(),
            confidence: score,
            quality: quality(score),
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn candidate(bvid: &str, title: &str, uploader: &str, duration: u64, tid: u32) -> Candidate {
        Candidate {
            bvid: bvid.into(),
            title: title.into(),
            uploader: uploader.into(),
            duration_seconds: duration,
            tid,
            page_count: 1,
            play_count: Some(100_000),
        }
    }

    #[test]
    fn normalization_strips_brackets_and_noise() {
        assert_eq!(clean_title("【4K修复】晴天 (Official MV)"), "晴天");
        assert_eq!(clean_title("稻香 - 高音质无损版"), "稻香");
        assert_eq!(normalize("ＡＢＣ　１２３！"), "abc123");
    }

    #[test]
    fn title_similarity_prefers_exact_contains() {
        assert!(title_similarity("周杰伦 - 晴天 官方MV", "晴天") > 0.8);
        assert!(title_similarity("晴天", "晴天") > 0.99);
        assert!(title_similarity("完全无关的内容", "晴天") < 0.2);
    }

    #[test]
    fn artist_matches_title_or_uploader() {
        let artists = vec!["周杰伦".to_owned()];
        assert!(artist_similarity(&artists, "周杰伦 晴天", "某某") >= 0.45);
        assert!(artist_similarity(&artists, "晴天", "周杰伦官方") >= 0.7);
        assert_eq!(artist_similarity(&artists, "晴天", "翻唱UP"), 0.0);
        assert_eq!(artist_similarity(&[], "晴天", "UP"), 0.5);
    }

    #[test]
    fn duration_outside_tolerance_is_rejected() {
        let official = candidate("BV1", "晴天", "周杰伦", 269, 3);
        assert!(score_candidate(&official, "晴天", &["周杰伦".into()], 269).is_some());
        assert!(score_candidate(&official, "晴天", &["周杰伦".into()], 320).is_none());
    }

    #[test]
    fn picks_official_audio_over_cover_and_collection() {
        let candidates = vec![
            candidate("BV_COVER", "晴天 - 翻唱", "翻唱UP", 260, 3),
            candidate("BV_COLLECTION", "周杰伦 晴天 合集 50首", "歌单UP", 260, 3),
            candidate("BV_OFFICIAL", "周杰伦《晴天》官方MV", "周杰伦", 269, 3),
        ];
        let best = pick_best(&candidates, "晴天", &["周杰伦".into()], 269).unwrap();
        assert_eq!(best.bvid, "BV_OFFICIAL");
        assert_eq!(best.quality, MatchQuality::High);
    }

    #[test]
    fn quality_thresholds_round_trip_with_the_cached_confidence() {
        assert_eq!(quality_for(ACCEPT_THRESHOLD), MatchQuality::High);
        assert_eq!(quality_for(ACCEPT_THRESHOLD - 0.01), MatchQuality::Low);
        assert_eq!(quality_for(LOW_CONFIDENCE_THRESHOLD), MatchQuality::Low);
        assert_eq!(
            quality_for(LOW_CONFIDENCE_THRESHOLD - 0.01),
            MatchQuality::None
        );
    }

    #[test]
    fn non_music_zone_and_multipage_are_penalized() {
        let music = candidate("BV_MUSIC", "晴天", "路人", 269, 3);
        let mut other = music.clone();
        other.bvid = "BV_OTHER".into();
        other.tid = 17;
        let mut pages = music.clone();
        pages.bvid = "BV_PAGES".into();
        pages.page_count = 20;
        let artists = ["周杰伦".to_owned()];
        let music_score = score_candidate(&music, "晴天", &artists, 269).unwrap();
        assert!(score_candidate(&other, "晴天", &artists, 269).unwrap() < music_score);
        assert!(score_candidate(&pages, "晴天", &artists, 269).unwrap() < music_score);
    }

    #[test]
    fn low_confidence_is_kept_for_manual_review() {
        // 歌名相近但不完全一致、无歌手信息、播放量低：分数落在低置信区间。
        let mut weak = candidate("BV_WEAK", "雨天", "路人", 269, 3);
        weak.play_count = Some(50);
        let choice = pick_best(&[weak], "晴天", &[], 269);
        match choice {
            Some(choice) => assert_eq!(choice.quality, MatchQuality::Low),
            None => panic!("low confidence candidate should be retained"),
        }
    }

    #[test]
    fn virtual_singer_and_original_tags_get_bonus() {
        let original = candidate("BV_ORIGINAL", "洛天依 原创 初投稿", "UP", 269, 3);
        let cover = candidate("BV_COVER", "洛天依 翻唱", "UP", 269, 3);
        let best = pick_best(&[cover, original], "洛天依", &["洛天依".into()], 269).unwrap();
        assert_eq!(best.bvid, "BV_ORIGINAL");
    }

    #[test]
    fn rainy_day_prefers_virtual_singer_original_over_cleaner_cover() {
        for artists in [vec!["洛天依".to_owned()], Vec::new()] {
            let mut original = candidate(
                "BV_VOCALOID",
                "【洛天依原创】“下雨天心情就会变好的天依” | RAINY DAY",
                "辻原一郎",
                152,
                3,
            );
            original.play_count = Some(97_000);
            let mut other = candidate(
                "BV_OTHER",
                "【日系清新都市电子】【原创曲】|《Rainy Day》",
                "辻原一郎",
                154,
                3,
            );
            other.play_count = Some(3_559);
            let best = pick_best(&[other, original], "Rainy Day", &artists, 152)
                .expect("candidate should match");
            assert_eq!(best.bvid, "BV_VOCALOID");
        }
    }

    #[test]
    fn cobalt_blue_prefers_feat_virtual_singer() {
        let mut feat = candidate(
            "BV_FEAT",
            "MV「Cobalt Blue」/ 东埋 feat.星尘 infinity【新世代音乐人】",
            "东埋DontMind",
            238,
            3,
        );
        feat.play_count = Some(8_913);
        let mut other = candidate(
            "BV_OTHER",
            "【YC1076】Cobalt Blue （钴蓝色）【歌影回战S3】",
            "VOCALOID吧",
            240,
            3,
        );
        other.play_count = Some(604);
        let best = pick_best(&[other, feat], "Cobalt Blue", &["星尘".to_owned()], 238)
            .expect("candidate should match");
        assert_eq!(best.bvid, "BV_FEAT");
    }
    #[test]
    fn ties_prefer_higher_play_count() {
        let low = candidate("BV_LOW", "晴天", "周杰伦", 269, 3);
        let mut high = candidate("BV_HIGH", "晴天", "周杰伦", 269, 3);
        high.play_count = Some(5_000_000);
        let best = pick_best(&[low, high], "晴天", &["周杰伦".into()], 269).unwrap();
        assert_eq!(best.bvid, "BV_HIGH");
    }

    #[test]
    fn official_uploader_beats_cover() {
        let cover = candidate("BV_COVER", "Letters to me 翻唱", "翻唱UP", 200, 3);
        let official = candidate("BV_OFFICIAL", "Letters to me", "歌手名", 200, 3);
        let best = pick_best(&[cover, official], "Letters to me", &["歌手名".into()], 200).unwrap();
        assert_eq!(best.bvid, "BV_OFFICIAL");
    }

    #[test]
    fn quality_thresholds() {
        assert_eq!(quality(0.9), MatchQuality::High);
        assert_eq!(quality(0.5), MatchQuality::Low);
        assert_eq!(quality(0.1), MatchQuality::None);
    }
}
