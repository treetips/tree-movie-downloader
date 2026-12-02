//! 起動時の外部ツール準備状態。
//!
//! 外部ツールの準備は Application の port が担い、ここでは進捗を GPUI の
//! 状態へ変換して画面へ通知する。準備が終わるまでメイン画面は表示しない。

use crate::application::i18n::t;
use std::sync::Arc;

use gpui_kit::Context;

use crate::application::tools::{BootstrapEvent, ManagedTools};

/// 起動時のツール準備フェーズ。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BootstrapPhase {
    /// 配布情報を確認している。
    Checking,
    /// ツールをダウンロードしている。
    Downloading {
        tool: String,
        received: u64,
        total: Option<u64>,
        step: usize,
        steps: usize,
    },
    /// ダウンロードしたツールを配置している。
    Installing {
        tool: String,
        step: usize,
        steps: usize,
    },
    /// すべてのツールが揃った。
    Ready,
    /// 準備に失敗した。再試行できる。
    Failed(String),
}

impl From<BootstrapEvent> for BootstrapPhase {
    fn from(event: BootstrapEvent) -> Self {
        match event {
            BootstrapEvent::Checking => Self::Checking,
            BootstrapEvent::Downloading {
                tool,
                received,
                total,
                step,
                steps,
            } => Self::Downloading {
                tool,
                received,
                total,
                step,
                steps,
            },
            BootstrapEvent::Installing { tool, step, steps } => {
                Self::Installing { tool, step, steps }
            }
            BootstrapEvent::Ready => Self::Ready,
            BootstrapEvent::Failed(message) => Self::Failed(message),
        }
    }
}

/// 起動時のツール準備を管理する。
pub struct ToolBootstrap {
    phase: BootstrapPhase,
    tools: Arc<dyn ManagedTools>,
    started: bool,
}

impl ToolBootstrap {
    pub fn new(tools: Arc<dyn ManagedTools>) -> Self {
        Self {
            phase: BootstrapPhase::Checking,
            tools,
            started: false,
        }
    }

    /// 準備を開始する。既にツールが揃っていれば通信せずに完了する。
    pub fn start(&mut self, cx: &mut Context<Self>) {
        if self.started {
            return;
        }
        self.started = true;

        self.phase = BootstrapPhase::Checking;
        cx.notify();

        let (sender, receiver) = smol::channel::unbounded();
        let tools = self.tools.clone();
        std::thread::spawn(move || tools.bootstrap(sender));

        cx.spawn(async move |this, cx| {
            let mut terminal_received = false;
            while let Ok(event) = receiver.recv().await {
                let finished = Self::is_terminal_bootstrap_event(&event);
                let phase = BootstrapPhase::from(event);
                if this
                    .update(cx, |state, cx| {
                        state.phase = phase;
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
                if finished {
                    terminal_received = true;
                    break;
                }
            }
            if !terminal_received {
                let _ = this.update(cx, |state, cx| {
                    state.phase =
                        BootstrapPhase::Failed(t("ツール準備処理が途中で終了しました。").into());
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn is_terminal_bootstrap_event(event: &BootstrapEvent) -> bool {
        matches!(event, BootstrapEvent::Ready | BootstrapEvent::Failed(_))
    }

    /// 失敗後に最初からやり直す。
    pub fn retry(&mut self, cx: &mut Context<Self>) {
        if !matches!(self.phase, BootstrapPhase::Failed(_)) {
            return;
        }
        self.started = false;
        self.phase = BootstrapPhase::Checking;
        self.start(cx);
    }

    pub fn phase(&self) -> &BootstrapPhase {
        &self.phase
    }

    pub fn is_ready(&self) -> bool {
        matches!(self.phase, BootstrapPhase::Ready)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_download_events_to_phases() {
        let phase = BootstrapPhase::from(BootstrapEvent::Downloading {
            tool: "yt-dlp".to_string(),
            received: 10,
            total: Some(100),
            step: 1,
            steps: 2,
        });
        assert_eq!(
            phase,
            BootstrapPhase::Downloading {
                tool: "yt-dlp".to_string(),
                received: 10,
                total: Some(100),
                step: 1,
                steps: 2,
            }
        );
    }

    #[test]
    fn reports_ready_only_after_the_ready_event() {
        let phase = BootstrapPhase::from(BootstrapEvent::Ready);
        assert!(matches!(phase, BootstrapPhase::Ready));
    }

    #[test]
    fn recognizes_terminal_bootstrap_events() {
        assert!(ToolBootstrap::is_terminal_bootstrap_event(
            &BootstrapEvent::Ready
        ));
        assert!(ToolBootstrap::is_terminal_bootstrap_event(
            &BootstrapEvent::Failed("failed".to_string())
        ));
        assert!(!ToolBootstrap::is_terminal_bootstrap_event(
            &BootstrapEvent::Checking
        ));
    }
}
