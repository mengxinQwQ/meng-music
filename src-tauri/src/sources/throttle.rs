//! 外部匹配的串行节流与退避。
//!
//! B站搜索对匿名高频请求会返回 HTTP/业务 `412`（风控），而外部歌单导入会一首接一首地搜。
//! 这里把所有外部匹配串行化，并在遇到风控时按指数退避，避免「匹配十几首后整条链路失败」。
//! 逻辑本身不依赖时钟，测试可以用合成的 `Instant` 驱动，不发起任何网络请求。

use std::time::{Duration, Instant};
use tokio::sync::Mutex;

/// 正常情况下的最小请求间隔。
pub(crate) const BASE_INTERVAL: Duration = Duration::from_millis(1_200);
/// 风控退避的上限。
pub(crate) const MAX_INTERVAL: Duration = Duration::from_millis(9_600);
/// 退避翻倍的最大次数，防止无限增长。
const MAX_BACKOFF_STEPS: u32 = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MatchOutcome {
    /// 本次匹配正常完成（无论是否匹配上）。
    Success,
    /// 被风控（412 / -412）。
    Throttled,
    /// 其它错误，保持现有间隔。
    Failed,
}

#[derive(Debug)]
pub(crate) struct QueueState {
    next_at: Option<Instant>,
    interval: Duration,
    backoff_steps: u32,
}

impl Default for QueueState {
    fn default() -> Self {
        Self {
            next_at: None,
            interval: BASE_INTERVAL,
            backoff_steps: 0,
        }
    }
}

impl QueueState {
    /// 预约下一个请求位置。返回 `None` 表示可以立即发请求；否则返回需要等待的时长。
    pub(crate) fn next_wait(&mut self, now: Instant) -> Option<Duration> {
        match self.next_at {
            Some(at) if at > now => Some(at - now),
            _ => {
                self.next_at = Some(now + self.interval);
                None
            }
        }
    }

    pub(crate) fn record(&mut self, now: Instant, outcome: MatchOutcome) {
        match outcome {
            MatchOutcome::Success => {
                self.backoff_steps = 0;
                self.interval = BASE_INTERVAL;
            }
            MatchOutcome::Failed => {}
            MatchOutcome::Throttled => {
                self.backoff_steps = (self.backoff_steps + 1).min(MAX_BACKOFF_STEPS);
                let scaled = BASE_INTERVAL.saturating_mul(1u32 << self.backoff_steps);
                self.interval = scaled.min(MAX_INTERVAL);
                // 风控时不要只等下一条的间隔，额外冷却一个完整间隔。
                self.next_at = Some(now + self.interval);
            }
        }
    }

    pub(crate) fn interval(&self) -> Duration {
        self.interval
    }

    pub(crate) fn backoff_steps(&self) -> u32 {
        self.backoff_steps
    }
}

/// 全局串行队列：同一时刻只有一个外部匹配在跑。
#[derive(Debug, Default)]
pub(crate) struct MatchQueue {
    state: Mutex<QueueState>,
}

impl MatchQueue {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// 等到允许发下一个请求为止。
    pub(crate) async fn acquire(&self) {
        loop {
            let wait = {
                let mut state = self.state.lock().await;
                state.next_wait(Instant::now())
            };
            match wait {
                Some(duration) => tokio::time::sleep(duration).await,
                None => return,
            }
        }
    }

    pub(crate) async fn record(&self, outcome: MatchOutcome) {
        self.state.lock().await.record(Instant::now(), outcome);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_slot_is_immediate_and_next_one_waits_one_interval() {
        let origin = Instant::now();
        let mut state = QueueState::default();
        assert_eq!(state.next_wait(origin), None);
        assert_eq!(state.next_wait(origin), Some(BASE_INTERVAL));
        assert_eq!(state.next_wait(origin + BASE_INTERVAL), None);
    }

    #[test]
    fn throttling_backs_off_exponentially_up_to_the_cap() {
        let origin = Instant::now();
        let mut state = QueueState::default();
        let mut seen = Vec::new();
        for step in 1..=5u32 {
            state.record(origin, MatchOutcome::Throttled);
            seen.push(state.interval());
            let expected_steps = step.min(MAX_BACKOFF_STEPS);
            assert_eq!(state.backoff_steps(), expected_steps);
        }
        assert_eq!(
            seen,
            vec![
                BASE_INTERVAL * 2,
                BASE_INTERVAL * 4,
                BASE_INTERVAL * 8,
                MAX_INTERVAL,
                MAX_INTERVAL,
            ]
        );
        // 风控后必须等到冷却结束才能再发请求。
        assert_eq!(state.next_wait(origin), Some(MAX_INTERVAL));
    }

    #[test]
    fn success_resets_the_backoff() {
        let origin = Instant::now();
        let mut state = QueueState::default();
        state.record(origin, MatchOutcome::Throttled);
        state.record(origin, MatchOutcome::Throttled);
        assert_eq!(state.interval(), BASE_INTERVAL * 4);
        state.record(origin, MatchOutcome::Success);
        assert_eq!(state.interval(), BASE_INTERVAL);
        assert_eq!(state.backoff_steps(), 0);
    }

    #[test]
    fn generic_failures_keep_the_current_interval() {
        let origin = Instant::now();
        let mut state = QueueState::default();
        state.record(origin, MatchOutcome::Throttled);
        let after_throttle = state.interval();
        state.record(origin, MatchOutcome::Failed);
        assert_eq!(state.interval(), after_throttle);
    }

    #[test]
    fn classify_matches_only_risk_control_errors() {
        assert_eq!(
            MatchOutcome::from_error_message("Bilibili search was rejected with HTTP 412."),
            MatchOutcome::Throttled
        );
        assert_eq!(
            MatchOutcome::from_error_message("Bilibili search returned code -412 as -412"),
            MatchOutcome::Throttled
        );
        assert_eq!(
            MatchOutcome::from_error_message("Bilibili search returned HTTP 500"),
            MatchOutcome::Failed
        );
    }
}

impl MatchOutcome {
    /// 从搜索错误文本判断是否属于风控。
    pub(crate) fn from_error_message(message: &str) -> Self {
        if message.contains("412") {
            Self::Throttled
        } else {
            Self::Failed
        }
    }
}
