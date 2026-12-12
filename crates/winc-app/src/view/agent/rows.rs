//! Reuse wrapping and selectable glyph geometry for unchanged transcript rows.
//!
//! Geometry is relative to a row, so scrolling and prepending history do not
//! invalidate it. Streaming replaces only the changed row's entry.

use std::collections::HashMap;
use std::rc::Rc;

use crate::app::agent::{TextBlock, TextKey};

pub(super) struct Plain {
    pub(super) lines: Rc<[String]>,
    pub(super) width: f32,
    pub(super) selection: Option<TextBlock>,
}

struct Entry {
    signature: u64,
    touched: u64,
    row: Rc<Plain>,
}

#[derive(Default)]
pub(crate) struct AgentRows {
    environment: u64,
    generation: u64,
    rows: HashMap<TextKey, Entry>,
    #[cfg(test)]
    pub(crate) measured: usize,
    #[cfg(test)]
    pub(crate) total_measured: usize,
}

impl AgentRows {
    pub(super) fn prepare(&mut self, environment: u64) {
        if self.environment != environment {
            self.rows.clear();
            self.environment = environment;
        }
        self.generation = self.generation.wrapping_add(1);
        #[cfg(test)]
        {
            self.measured = 0;
        }
    }

    pub(super) fn layout(
        &mut self,
        key: Option<TextKey>,
        signature: u64,
        build: impl FnOnce() -> Plain,
    ) -> Rc<Plain> {
        if let Some(entry) = key.and_then(|key| self.rows.get_mut(&key))
            && entry.signature == signature
        {
            entry.touched = self.generation;
            return Rc::clone(&entry.row);
        }
        #[cfg(test)]
        {
            self.measured += 1;
            self.total_measured += 1;
        }
        let row = Rc::new(build());
        if let Some(key) = key {
            self.rows.insert(
                key,
                Entry {
                    signature,
                    touched: self.generation,
                    row: Rc::clone(&row),
                },
            );
        }
        row
    }

    pub(super) fn finish(&mut self) {
        self.rows
            .retain(|_, entry| entry.touched == self.generation);
    }
}
