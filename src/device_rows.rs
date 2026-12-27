// One revision per filtered snapshot. Never interpret a delayed ListView event
// against a newer snapshot, even if its row number is still in range.
#[derive(Default)]
pub(crate) struct DeviceRows {
    pub(crate) indices: Vec<usize>,
    pub(crate) revision: u64,
}

impl DeviceRows {
    pub(crate) fn replace(&mut self, indices: Vec<usize>) {
        self.revision = self.revision.wrapping_add(1);
        self.indices = indices;
    }

    pub(crate) fn selected_row(&self, selected: Option<usize>) -> Option<usize> {
        let index = selected?;
        self.indices.iter().position(|&i| i == index)
    }

    pub(crate) fn resolve(&self, revision: u64, row: Option<usize>) -> Option<usize> {
        if revision != self.revision {
            return None;
        }
        self.indices.get(row?).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backspace_can_move_selection_beyond_old_list_length() {
        let names = ["Mi 7", "Redmi 7", "Redmi 17", "Redmi K70", "Redmi K70 Pro"];
        let mut rows = DeviceRows::default();
        let filter = |query: &str| {
            names
                .iter()
                .enumerate()
                .filter_map(|(i, name)| name.contains(query).then_some(i))
                .collect()
        };
        rows.replace(filter("70"));
        let old = rows.revision;
        let selected = rows.resolve(old, Some(1));
        assert_eq!(selected, Some(4));
        rows.replace(filter("7"));
        assert_eq!(rows.selected_row(selected), Some(4));
        assert_eq!(rows.resolve(old, Some(1)), None);
        assert_eq!(rows.resolve(rows.revision, Some(4)), selected);
    }

    #[test]
    fn repeated_delete_clear_and_empty_results() {
        let names = ["Mi 8", "Mi 12", "Redmi 120", "Model 1200"];
        let mut rows = DeviceRows::default();
        for (query, expected) in [("1200", 0), ("120", 1), ("12", 2), ("1", 2), ("", 3)] {
            let previous = rows.revision;
            rows.replace(
                names
                    .iter()
                    .enumerate()
                    .filter_map(|(i, name)| name.contains(query).then_some(i))
                    .collect(),
            );
            assert_eq!(rows.selected_row(Some(3)), Some(expected));
            assert_eq!(rows.resolve(previous, Some(0)), None);
            assert_eq!(rows.resolve(rows.revision, Some(expected)), Some(3));
        }
        rows.replace(vec![]);
        assert_eq!(rows.selected_row(Some(3)), None);
        assert_eq!(rows.resolve(rows.revision, Some(0)), None);
        assert_eq!(rows.resolve(rows.revision, None), None);
    }
}
