//! In-place Slint `VecModel` synchronization so scroll position, focus and row identities
//! survive partial updates.

use slint::{Model, ModelRc, VecModel};

/// Summary of mutations performed by [`sync_rows`] on an existing `VecModel`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RowSync {
    /// Number of middle rows updated in place via `set_row_data`.
    pub changed: usize,
    /// Number of middle rows inserted via `insert`.
    pub inserted: usize,
    /// Number of middle rows removed via `remove`.
    pub removed: usize,
    /// `true` when the model transitioned to or from empty via `set_vec`.
    pub reset: bool,
}

/// Updates `model` in place to match `rows` using `same` for row equivalence.
///
/// Matches common prefix and suffix first, then updates/inserts/removes only the middle span so a
/// single replace, insert or remove emits a single model notification.
pub fn sync_rows<T: Clone + 'static>(model: &VecModel<T>, rows: Vec<T>, same: impl Fn(&T, &T) -> bool) -> RowSync {
    let old_len = model.row_count();
    let new_len = rows.len();

    if old_len == 0 && new_len == 0 {
        return RowSync::default();
    }
    if old_len == 0 || new_len == 0 {
        model.set_vec(rows);
        return RowSync { reset: true, ..Default::default() };
    }

    let min_len = old_len.min(new_len);
    let mut prefix = 0;
    while prefix < min_len {
        let Some(old_row) = model.row_data(prefix) else {
            break;
        };
        if same(&old_row, &rows[prefix]) {
            prefix += 1;
        } else {
            break;
        }
    }

    let max_suffix = min_len - prefix;
    let mut suffix = 0;
    while suffix < max_suffix {
        let Some(old_row) = model.row_data(old_len - 1 - suffix) else {
            break;
        };
        if same(&old_row, &rows[new_len - 1 - suffix]) {
            suffix += 1;
        } else {
            break;
        }
    }

    let old_mid = old_len - prefix - suffix;
    let new_mid = new_len - prefix - suffix;
    let overlap = old_mid.min(new_mid);

    let mut out = RowSync::default();
    for i in 0..overlap {
        let idx = prefix + i;
        let unchanged = model.row_data(idx).is_some_and(|old_row| same(&old_row, &rows[idx]));
        if !unchanged {
            model.set_row_data(idx, rows[idx].clone());
            out.changed += 1;
        }
    }

    if new_mid > old_mid {
        for (k, item) in rows.into_iter().skip(prefix + old_mid).take(new_mid - old_mid).enumerate() {
            model.insert(prefix + old_mid + k, item);
            out.inserted += 1;
        }
    } else if old_mid > new_mid {
        for _ in 0..(old_mid - new_mid) {
            model.remove(prefix + new_mid);
            out.removed += 1;
        }
    }

    out
}

/// Updates `current` in place when it wraps a [`VecModel`], returning `None`. Otherwise builds a
/// fresh [`ModelRc<T>`] that the caller must assign to the Slint property.
pub fn sync_model<T: Clone + 'static>(
    current: &ModelRc<T>,
    rows: Vec<T>,
    same: impl Fn(&T, &T) -> bool,
) -> Option<ModelRc<T>> {
    if let Some(vec_model) = current.as_any().downcast_ref::<VecModel<T>>() {
        sync_rows(vec_model, rows, same);
        None
    } else {
        Some(ModelRc::new(VecModel::from(rows)))
    }
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use proptest::prelude::*;

    use super::*;

    fn collect_vec<T: Clone + 'static>(model: &VecModel<T>) -> Vec<T> {
        (0..model.row_count()).map(|i| model.row_data(i).unwrap()).collect()
    }

    #[test]
    fn sync_rows_leaves_an_unchanged_model_untouched() {
        let model = VecModel::from(vec![1, 2, 3]);
        assert_eq!(sync_rows(&model, vec![1, 2, 3], |a, b| a == b), RowSync::default());
        assert_eq!(collect_vec(&model), [1, 2, 3]);
    }

    #[test]
    fn sync_rows_sets_only_changed_rows() {
        let model = VecModel::from(vec![1, 2, 3]);
        assert_eq!(sync_rows(&model, vec![1, 9, 3], |a, b| a == b), RowSync { changed: 1, ..Default::default() });
        assert_eq!(collect_vec(&model), [1, 9, 3]);
    }

    #[test]
    fn sync_rows_inserts_a_row_with_one_insert() {
        let model = VecModel::from(vec![1, 2, 3]);
        assert_eq!(sync_rows(&model, vec![1, 2, 7, 3], |a, b| a == b), RowSync { inserted: 1, ..Default::default() });
        assert_eq!(collect_vec(&model), [1, 2, 7, 3]);
    }

    #[test]
    fn sync_rows_removes_a_row_with_one_remove() {
        let model = VecModel::from(vec![1, 2, 3, 4]);
        assert_eq!(sync_rows(&model, vec![1, 3, 4], |a, b| a == b), RowSync { removed: 1, ..Default::default() });
        assert_eq!(collect_vec(&model), [1, 3, 4]);
    }

    #[test]
    fn sync_rows_prepends_a_history_row_with_one_insert() {
        let model = VecModel::from(vec!["b", "a"]);
        assert_eq!(
            sync_rows(&model, vec!["c", "b", "a"], |a, b| a == b),
            RowSync { inserted: 1, ..Default::default() }
        );
        assert_eq!(collect_vec(&model), ["c", "b", "a"]);
    }

    #[test]
    fn sync_rows_fills_and_empties_with_one_reset() {
        let model = VecModel::<i32>::default();
        assert_eq!(sync_rows(&model, vec![1, 2], |a, b| a == b), RowSync { reset: true, ..Default::default() });
        assert_eq!(model.row_count(), 2);

        assert_eq!(sync_rows(&model, Vec::new(), |a, b| a == b), RowSync { reset: true, ..Default::default() });
        assert_eq!(model.row_count(), 0);
    }

    #[test]
    fn sync_model_replaces_only_a_model_that_is_not_a_vec_model() {
        let default_model = ModelRc::<i32>::default();
        let replaced = sync_model(&default_model, vec![4, 5], |a, b| a == b).expect("replaces non-VecModel");
        assert_eq!((0..replaced.row_count()).map(|i| replaced.row_data(i).unwrap()).collect::<Vec<_>>(), [4, 5]);

        let vec_model = Rc::new(VecModel::from(vec![1, 2]));
        let wrapped = ModelRc::from(Rc::clone(&vec_model));
        assert!(sync_model(&wrapped, vec![1, 9], |a, b| a == b).is_none());
        assert_eq!(collect_vec(&vec_model), [1, 9]);
    }

    fn is_single_edit(old: &[u8], new: &[u8]) -> bool {
        if old.len() == new.len() {
            old.iter().zip(new).filter(|(a, b)| a != b).count() == 1
        } else if old.len() + 1 == new.len() {
            let p = old.iter().zip(new).take_while(|(a, b)| a == b).count();
            old[p..] == new[p + 1..]
        } else if new.len() + 1 == old.len() {
            let p = old.iter().zip(new).take_while(|(a, b)| a == b).count();
            new[p..] == old[p + 1..]
        } else {
            false
        }
    }

    proptest! {
        #[test]
        fn sync_rows_always_ends_equal_to_the_new_rows(
            old in prop::collection::vec(any::<u8>(), 0..40),
            new in prop::collection::vec(any::<u8>(), 0..40),
        ) {
            let model = VecModel::from(old.clone());
            let stats = sync_rows(&model, new.clone(), |a, b| a == b);
            prop_assert_eq!(collect_vec(&model), new.clone());

            if old == new {
                prop_assert_eq!(stats, RowSync::default());
            } else if old.is_empty() ^ new.is_empty() {
                prop_assert!(stats.reset);
                prop_assert_eq!((stats.changed, stats.inserted, stats.removed), (0, 0, 0));
            } else if is_single_edit(&old, &new) {
                prop_assert!(!stats.reset);
                prop_assert_eq!(stats.changed + stats.inserted + stats.removed, 1);
            }
        }
    }
}
