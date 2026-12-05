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

    pub fn can_clear_queue(running: bool, empty: bool, updating: bool) -> bool {
        !running && !empty && !updating
    }

    pub fn can_start_queue(running: bool, has_pending: bool) -> bool {
        !running && has_pending
    }

    /// キューがない間だけ URL 追加ボタンを流光で強調する。
    pub fn add_button_highlighted(empty: bool, running: bool) -> bool {
        empty && Self::can_add_urls(running)
    }

    /// 開始できる項目がある間だけ開始ボタンを流光で強調する。
    pub fn start_button_highlighted(running: bool, has_pending: bool, updating: bool) -> bool {
        Self::can_start_queue(running, has_pending) && !updating
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toolbar_actions_respect_running_and_queue_state() {
        assert!(AppViewModel::can_add_urls(false));
        assert!(!AppViewModel::can_add_urls(true));

        assert!(AppViewModel::can_clear_queue(false, false, false));
        assert!(!AppViewModel::can_clear_queue(false, true, false));
        assert!(!AppViewModel::can_clear_queue(false, false, true));
        assert!(!AppViewModel::can_clear_queue(true, false, false));
        assert!(!AppViewModel::can_clear_queue(true, true, true));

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
