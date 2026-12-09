//! Live buffer bounded by item count and bytes. Oldest items are evicted
//! first and counted, so a reader can tell what it missed.

use std::collections::VecDeque;

use super::LiveItem;

#[derive(Debug)]
pub struct Ring {
    items: VecDeque<LiveItem>,
    bytes: usize,
    max_items: usize,
    max_bytes: usize,
    pub evicted: u64,
}

impl Ring {
    pub fn new(max_items: usize, max_bytes: usize) -> Self {
        Self {
            items: VecDeque::new(),
            bytes: 0,
            max_items: max_items.max(1),
            max_bytes: max_bytes.max(1),
            evicted: 0,
        }
    }

    pub fn iter(&self) -> impl DoubleEndedIterator<Item = &LiveItem> {
        self.items.iter()
    }

    pub fn push(&mut self, item: LiveItem) {
        self.bytes += item.cost();
        self.items.push_back(item);
        while self.items.len() > self.max_items
            || (self.bytes > self.max_bytes && self.items.len() > 1)
        {
            if let Some(old) = self.items.pop_front() {
                self.bytes -= old.cost();
                self.evicted += 1;
            }
        }
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn bytes(&self) -> usize {
        self.bytes
    }

    /// Items with `seq > after`, at most `max`, and how many such items were
    /// already evicted (the reader fell behind the buffer).
    pub fn after(&self, after: u64, max: usize) -> (Vec<LiveItem>, u64) {
        let start = self.items.partition_point(|i| i.seq <= after);
        let missed = match self.items.get(start) {
            Some(first) if first.seq > after + 1 && start == 0 => first.seq - after - 1,
            _ => 0,
        };
        (
            self.items.iter().skip(start).take(max).cloned().collect(),
            missed,
        )
    }
}
