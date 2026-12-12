//! アプリシェルの画面状態とコマンド可否。

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Batch,
    Quick,
    Settings,
    About,
}

pub struct AppViewModel {
    page: Page,
    running: bool,
}

impl AppViewModel {
    pub fn new(running: bool) -> Self {
        Self {
            page: Page::Batch,
            running,
        }
    }

    pub fn page(&self) -> Page {
        self.page
    }

    pub fn running(&self) -> bool {
        self.running
    }

    pub fn set_page(&mut self, page: Page) {
        self.page = page;
    }

    pub fn set_running(&mut self, running: bool) {
        self.running = running;
    }

    pub fn can_add_urls(running: bool) -> bool {
        !running
    }

    /// 一括操作の「キューを全削除する」が実行できるか。
    pub fn can_delete_all_queue(running: bool, empty: bool, updating: bool) -> bool {
        !running && !empty && !updating
    }

    /// 一括操作の「完了・スキップのキューを削除」が実行できるか。
    pub fn can_remove_completed_and_skipped(
        running: bool,
        has_target: bool,
        updating: bool,
    ) -> bool {
        !running && has_target && !updating
    }

    /// 一括操作の「未完了のキューのURLをコピー」が実行できるか。
    /// 実行中でも読み取りだけなので可能。更新処理中はできない。
    pub fn can_copy_incomplete_urls(has_target: bool, updating: bool) -> bool {
        has_target && !updating
    }

    pub fn can_start_queue(running: bool, has_startable: bool) -> bool {
        !running && has_startable
    }

    /// キューがない間だけ URL 追加ボタンを流光で強調する。
    pub fn add_button_highlighted(empty: bool, running: bool) -> bool {
        empty && Self::can_add_urls(running)
    }

    /// 開始できる項目がある間だけ開始ボタンを流光で強調する。
    pub fn start_button_highlighted(running: bool, has_startable: bool, updating: bool) -> bool {
        Self::can_start_queue(running, has_startable) && !updating
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toolbar_actions_respect_running_and_queue_state() {
        assert!(AppViewModel::can_add_urls(false));
        assert!(!AppViewModel::can_add_urls(true));

        assert!(AppViewModel::can_delete_all_queue(false, false, false));
        assert!(!AppViewModel::can_delete_all_queue(false, true, false));
        assert!(!AppViewModel::can_delete_all_queue(false, false, true));
        assert!(!AppViewModel::can_delete_all_queue(true, false, false));
        assert!(!AppViewModel::can_delete_all_queue(true, true, true));

        assert!(AppViewModel::can_remove_completed_and_skipped(
            false, true, false
        ));
        assert!(!AppViewModel::can_remove_completed_and_skipped(
            false, false, false
        ));
        assert!(!AppViewModel::can_remove_completed_and_skipped(
            false, true, true
        ));
        assert!(!AppViewModel::can_remove_completed_and_skipped(
            true, true, false
        ));

        assert!(AppViewModel::can_copy_incomplete_urls(true, false));
        assert!(!AppViewModel::can_copy_incomplete_urls(false, false));
        assert!(!AppViewModel::can_copy_incomplete_urls(true, true));

        assert!(AppViewModel::can_start_queue(false, true));
        assert!(!AppViewModel::can_start_queue(true, true));
        assert!(!AppViewModel::can_start_queue(false, false));
        assert!(!AppViewModel::can_start_queue(true, false));
    }

    #[test]
    fn flowing_highlight_follows_the_next_action() {
        assert!(AppViewModel::add_button_highlighted(true, false));
        assert!(!AppViewModel::add_button_highlighted(false, false));
        assert!(!AppViewModel::add_button_highlighted(true, true));

        assert!(AppViewModel::start_button_highlighted(false, true, false));
        assert!(!AppViewModel::start_button_highlighted(false, false, false));
        assert!(!AppViewModel::start_button_highlighted(true, true, false));
        assert!(!AppViewModel::start_button_highlighted(false, true, true));
    }
}
