//! Id-addressed tables for the dictionaries: entries remember the newest
//! frame that used them, and garbage collection frees the rest.

/// One table of interned values. Ids are reused after a collection; a freed
/// id is never referenced again, because only frames older than the oldest
/// kept frame used it.
pub(crate) struct Slots<T> {
    items: Vec<Option<(T, u32)>>,
    free: Vec<u32>,
    live: usize,
}

impl<T> Default for Slots<T> {
    fn default() -> Self {
        Self {
            items: Vec::new(),
            free: Vec::new(),
            live: 0,
        }
    }
}

impl<T> Slots<T> {
    /// Store `value`, used by frame `serial`. Returns its id.
    pub(crate) fn add(&mut self, value: T, serial: u32) -> u32 {
        self.live += 1;
        if let Some(id) = self.free.pop() {
            self.items[id as usize] = Some((value, serial));
            return id;
        }
        self.items.push(Some((value, serial)));
        u32::try_from(self.items.len() - 1).unwrap_or(u32::MAX)
    }

    pub(crate) fn get(&self, id: u32) -> Option<&T> {
        self.items
            .get(id as usize)
            .and_then(Option::as_ref)
            .map(|(value, _)| value)
    }

    /// Mark `id` as used by frame `serial`.
    pub(crate) fn touch(&mut self, id: u32, serial: u32) {
        if let Some(Some((_, last))) = self.items.get_mut(id as usize) {
            *last = (*last).max(serial);
        }
    }

    /// Newest frame that used `id`.
    #[cfg(test)]
    pub(crate) fn last_used(&self, id: u32) -> Option<u32> {
        self.items
            .get(id as usize)
            .and_then(Option::as_ref)
            .map(|(_, last)| *last)
    }

    /// Free every entry no frame from `floor` on uses. Calls `gone` with each
    /// freed value so the caller can drop its lookup keys.
    pub(crate) fn collect(&mut self, floor: u32, mut gone: impl FnMut(u32, &T)) {
        for (id, slot) in self.items.iter_mut().enumerate() {
            if slot.as_ref().is_some_and(|(_, last)| *last < floor) {
                let id = u32::try_from(id).unwrap_or(u32::MAX);
                if let Some((value, _)) = slot.take() {
                    gone(id, &value);
                }
                self.free.push(id);
                self.live -= 1;
            }
        }
    }

    /// Live entries.
    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.live
    }

    /// Live entries with their ids.
    #[cfg(test)]
    pub(crate) fn iter(&self) -> impl Iterator<Item = (u32, &T)> + '_ {
        self.items.iter().enumerate().filter_map(|(id, slot)| {
            let (value, _) = slot.as_ref()?;
            Some((u32::try_from(id).unwrap_or(u32::MAX), value))
        })
    }

    /// Bytes of the table itself, without what the values point to.
    pub(crate) fn table_bytes(&self) -> usize {
        self.items.capacity() * std::mem::size_of::<Option<(T, u32)>>() + self.free.capacity() * 4
    }
}

/// A small set of values that are never collected (states, score classes,
/// projects). Linear search: there are only a handful.
pub(crate) struct Palette<T> {
    items: Vec<T>,
}

impl<T> Default for Palette<T> {
    fn default() -> Self {
        Self { items: Vec::new() }
    }
}

impl<T: PartialEq + Clone> Palette<T> {
    /// The id of `value`, added when new.
    pub(crate) fn id(&mut self, value: &T) -> u32 {
        if let Some(at) = self.items.iter().position(|item| item == value) {
            return u32::try_from(at).unwrap_or(u32::MAX);
        }
        self.items.push(value.clone());
        u32::try_from(self.items.len() - 1).unwrap_or(u32::MAX)
    }

    pub(crate) fn get(&self, id: u32) -> Option<&T> {
        self.items.get(id as usize)
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.items.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collection_frees_only_entries_older_than_the_floor_and_reuses_ids() {
        let mut slots = Slots::default();
        let a = slots.add("a", 1);
        let b = slots.add("b", 2);
        slots.touch(a, 5);
        let mut freed = Vec::new();
        slots.collect(3, |id, value| freed.push((id, *value)));
        assert_eq!(freed, [(b, "b")]);
        assert_eq!(slots.len(), 1);
        assert_eq!(slots.get(a), Some(&"a"));
        assert_eq!(slots.get(b), None);
        assert_eq!(slots.add("c", 6), b);
        assert_eq!(slots.last_used(b), Some(6));
        let mut palette = Palette::default();
        assert_eq!((palette.id(&7), palette.id(&8), palette.id(&7)), (0, 1, 0));
        assert_eq!(palette.len(), 2);
    }
}
