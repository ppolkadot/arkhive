use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchKey {
    Up,
    Down,
    Enter,
    Escape,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyAction {
    None,
    ScrollTo(usize),
    Open(usize),
    ClearQuery,
    ClearSelection,
}

#[derive(Default)]
pub struct Selection(Option<usize>);

impl Selection {
    pub fn index(&self) -> Option<usize> {
        self.0
    }

    pub fn clear(&mut self) {
        self.0 = None;
    }

    pub fn select(&mut self, index: usize) {
        self.0 = Some(index);
    }

    pub fn handle(&mut self, key: SearchKey, len: usize, query_empty: bool) -> KeyAction {
        match key {
            SearchKey::Escape if !query_empty => KeyAction::ClearQuery,
            SearchKey::Escape => {
                self.clear();
                KeyAction::ClearSelection
            }
            SearchKey::Enter => self
                .0
                .filter(|index| *index < len)
                .map_or(KeyAction::None, KeyAction::Open),
            SearchKey::Up | SearchKey::Down if len == 0 => KeyAction::None,
            SearchKey::Up | SearchKey::Down => {
                let next = self.0.map_or(0, |index| {
                    let index = index.min(len - 1);
                    match key {
                        SearchKey::Up => index.saturating_sub(1),
                        _ => (index + 1).min(len - 1),
                    }
                });
                if self.0 == Some(next) {
                    KeyAction::None
                } else {
                    self.select(next);
                    KeyAction::ScrollTo(next)
                }
            }
        }
    }
}

#[derive(Default)]
pub struct Debounce(Option<Instant>);

impl Debounce {
    const DELAY: Duration = Duration::from_millis(200);

    pub fn schedule(&mut self, now: Instant) {
        self.0 = Some(now + Self::DELAY);
    }

    pub fn clear(&mut self) {
        self.0 = None;
    }

    pub fn remaining(&self, now: Instant) -> Option<Duration> {
        self.0.map(|due| due.saturating_duration_since(now))
    }

    pub fn take_due(&mut self, now: Instant) -> bool {
        if self.0.is_some_and(|due| now >= due) {
            self.clear();
            true
        } else {
            false
        }
    }
}

#[derive(Default)]
pub struct Sequence(u64);

impl Sequence {
    pub fn advance(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(1);
        self.0
    }

    pub fn accepts(&self, sequence: u64) -> bool {
        self.0 == sequence
    }

    pub fn current(&self) -> u64 {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use crate::state::{Debounce, KeyAction, SearchKey, Selection, Sequence};
    use std::time::{Duration, Instant};

    #[test]
    fn keyboard_selection_clamps_and_enter_opens_selected() {
        let mut selection = Selection::default();
        assert_eq!(selection.handle(SearchKey::Enter, 0, true), KeyAction::None);
        assert_eq!(selection.handle(SearchKey::Down, 0, true), KeyAction::None);
        assert_eq!(
            selection.handle(SearchKey::Up, 3, true),
            KeyAction::ScrollTo(0)
        );
        assert_eq!(selection.handle(SearchKey::Up, 3, true), KeyAction::None);
        assert_eq!(
            selection.handle(SearchKey::Down, 3, true),
            KeyAction::ScrollTo(1)
        );
        assert_eq!(
            selection.handle(SearchKey::Down, 3, true),
            KeyAction::ScrollTo(2)
        );
        assert_eq!(selection.handle(SearchKey::Down, 3, true), KeyAction::None);
        assert_eq!(
            selection.handle(SearchKey::Enter, 3, true),
            KeyAction::Open(2)
        );
    }

    #[test]
    fn escape_clears_query_before_selection() {
        let mut selection = Selection::default();
        selection.select(0);
        assert_eq!(
            selection.handle(SearchKey::Escape, 1, false),
            KeyAction::ClearQuery
        );
        assert_eq!(selection.index(), Some(0));
        assert_eq!(
            selection.handle(SearchKey::Escape, 1, true),
            KeyAction::ClearSelection
        );
        assert_eq!(selection.index(), None);
    }

    #[test]
    fn debounce_restarts_on_edit_and_fires_once_at_200_ms() {
        let mut debounce = Debounce::default();
        let start = Instant::now();
        let edit = start + Duration::from_millis(100);
        debounce.schedule(start);
        debounce.schedule(edit);
        assert_eq!(debounce.remaining(edit), Some(Duration::from_millis(200)));
        assert!(!debounce.take_due(edit + Duration::from_millis(199)));
        assert!(debounce.take_due(edit + Duration::from_millis(200)));
        assert!(!debounce.take_due(edit + Duration::from_millis(201)));
        debounce.schedule(edit);
        debounce.clear();
        assert_eq!(debounce.remaining(edit), None);
    }

    #[test]
    fn sequence_rejects_stale_and_invalidated_responses() {
        let mut sequence = Sequence::default();
        let first = sequence.advance();
        let second = sequence.advance();
        assert!(!sequence.accepts(first));
        assert!(sequence.accepts(second));
        sequence.advance();
        assert!(!sequence.accepts(second));
    }
}
