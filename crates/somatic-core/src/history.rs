/// Snapshot-based Undo/Redo history with action descriptions and optional transaction coalescing.
#[derive(Clone, Debug)]
pub struct HistoryEntry<T> {
    pub label: String,
    pub state: T,
}

#[derive(Clone, Debug)]
pub struct History<T> {
    undo_stack: Vec<HistoryEntry<T>>,
    redo_stack: Vec<HistoryEntry<T>>,
    max_entries: usize,
    pending_checkpoint: Option<HistoryEntry<T>>,
}

impl<T: Clone + PartialEq> History<T> {
    pub fn new(max_entries: usize) -> Self {
        Self {
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            max_entries: max_entries.max(8),
            pending_checkpoint: None,
        }
    }

    /// Record a discrete edit: pass the state *before* the edit and its label.
    pub fn push(&mut self, label: impl Into<String>, previous_state: T) {
        self.pending_checkpoint = None;
        self.redo_stack.clear();
        self.undo_stack.push(HistoryEntry {
            label: label.into(),
            state: previous_state,
        });
        if self.undo_stack.len() > self.max_entries {
            self.undo_stack.remove(0);
        }
    }

    /// Begin a continuous edit (e.g., dragging components on canvas).
    pub fn begin_transaction(&mut self, label: impl Into<String>, initial_state: T) {
        if self.pending_checkpoint.is_none() {
            self.pending_checkpoint = Some(HistoryEntry {
                label: label.into(),
                state: initial_state,
            });
        }
    }

    /// Commit a continuous edit if the state actually changed.
    pub fn commit_transaction(&mut self, current_state: &T) {
        if let Some(entry) = self.pending_checkpoint.take()
            && &entry.state != current_state
        {
            self.redo_stack.clear();
            self.undo_stack.push(entry);
            if self.undo_stack.len() > self.max_entries {
                self.undo_stack.remove(0);
            }
        }
    }

    pub fn cancel_transaction(&mut self) {
        self.pending_checkpoint = None;
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    pub fn undo_label(&self) -> Option<&str> {
        self.undo_stack.last().map(|e| e.label.as_str())
    }

    pub fn redo_label(&self) -> Option<&str> {
        self.redo_stack.last().map(|e| e.label.as_str())
    }

    pub fn undo(&mut self, current_state: T) -> Option<T> {
        self.pending_checkpoint = None;
        let entry = self.undo_stack.pop()?;
        let label = entry.label.clone();
        self.redo_stack.push(HistoryEntry {
            label,
            state: current_state,
        });
        Some(entry.state)
    }

    pub fn redo(&mut self, current_state: T) -> Option<T> {
        self.pending_checkpoint = None;
        let entry = self.redo_stack.pop()?;
        let label = entry.label.clone();
        self.undo_stack.push(HistoryEntry {
            label,
            state: current_state,
        });
        Some(entry.state)
    }

    pub fn clear(&mut self) {
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.pending_checkpoint = None;
    }
}
