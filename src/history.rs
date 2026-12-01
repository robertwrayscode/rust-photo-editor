//! Undo/redo, stored as whole-document snapshots with a memory budget.

use crate::document::Document;

pub struct Entry {
    pub label: String,
    pub doc: Document,
}

pub struct History {
    /// States before each change, oldest first.
    pub past: Vec<Entry>,
    /// Undone states, most recently undone last.
    pub future: Vec<Entry>,
    /// Label of the change that produced the current state.
    pub current_label: String,
    budget_bytes: usize,
}

fn doc_bytes(d: &Document) -> usize {
    d.layers.iter().map(|l| l.pixels.as_raw().len()).sum::<usize>()
        + d.selection.as_ref().map_or(0, |s| s.as_raw().len())
}

impl History {
    pub fn new(label: &str) -> Self {
        Self { past: Vec::new(), future: Vec::new(), current_label: label.into(), budget_bytes: if cfg!(target_arch = "wasm32") { 400 << 20 } else { 2 << 30 } }
    }

    /// Record `doc` (the state *before* a change named `label`).
    pub fn push(&mut self, label: &str, doc: &Document) {
        let prev = std::mem::replace(&mut self.current_label, label.into());
        self.past.push(Entry { label: prev, doc: doc.clone() });
        self.future.clear();
        // Drop the oldest steps once over budget, but always keep a few.
        while self.past.len() > 5 && self.past.iter().map(|e| doc_bytes(&e.doc)).sum::<usize>() > self.budget_bytes {
            self.past.remove(0);
        }
        while self.past.len() > 200 {
            self.past.remove(0);
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.past.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.future.is_empty()
    }

    pub fn undo(&mut self, doc: &mut Document) -> bool {
        let Some(e) = self.past.pop() else { return false };
        let cur = std::mem::replace(doc, e.doc);
        let label = std::mem::replace(&mut self.current_label, e.label);
        self.future.push(Entry { label, doc: cur });
        true
    }

    pub fn redo(&mut self, doc: &mut Document) -> bool {
        let Some(e) = self.future.pop() else { return false };
        let cur = std::mem::replace(doc, e.doc);
        let label = std::mem::replace(&mut self.current_label, e.label);
        self.past.push(Entry { label, doc: cur });
        true
    }

    /// Throw away the change in progress (e.g. a brush stroke cancelled by a two-finger gesture)
    /// without keeping it for redo.
    pub fn discard_last(&mut self, doc: &mut Document) {
        if let Some(e) = self.past.pop() {
            *doc = e.doc;
            self.current_label = e.label;
        }
    }

    /// Labels of all states, oldest first, and the index of the current one.
    pub fn timeline(&self) -> (Vec<&str>, usize) {
        let mut v: Vec<&str> = self.past.iter().map(|e| e.label.as_str()).collect();
        let cur = v.len();
        v.push(&self.current_label);
        v.extend(self.future.iter().rev().map(|e| e.label.as_str()));
        (v, cur)
    }

    /// Jump to state `i` of [`Self::timeline`].
    pub fn jump_to(&mut self, i: usize, doc: &mut Document) {
        let (_, cur) = self.timeline();
        for _ in i..cur {
            self.undo(doc);
        }
        for _ in cur..i {
            self.redo(doc);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    #[test]
    fn undo_redo_roundtrip() {
        let mut doc = Document::new(2, 2, Rgba([0, 0, 0, 255]));
        let mut h = History::new("Open");
        h.push("Add layer", &doc);
        doc.add_layer();
        h.push("Add layer", &doc);
        doc.add_layer();
        assert_eq!(doc.layers.len(), 3);
        h.undo(&mut doc);
        h.undo(&mut doc);
        assert_eq!(doc.layers.len(), 1);
        assert!(!h.can_undo());
        h.redo(&mut doc);
        assert_eq!(doc.layers.len(), 2);
        h.jump_to(2, &mut doc);
        assert_eq!(doc.layers.len(), 3);
        assert_eq!(h.timeline().0, vec!["Open", "Add layer", "Add layer"]);
    }
}
