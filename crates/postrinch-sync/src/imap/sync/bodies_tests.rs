use super::*;

fn waiting(sizes: &[u64]) -> Vec<(ProviderMessageId, u64)> {
    sizes
        .iter()
        .enumerate()
        .map(|(i, &size)| (ProviderMessageId(i.to_string()), size))
        .collect()
}

/// Each batch as the indexes of its messages.
fn cut(sizes: &[u64], count: usize, bytes: u64) -> Vec<Vec<usize>> {
    batches(waiting(sizes), count, bytes)
        .map(|batch| batch.iter().map(|id| id.0.parse().unwrap()).collect())
        .collect()
}

#[test]
fn small_messages_go_by_the_count() {
    assert_eq!(
        cut(&[10; 7], 3, 1_000),
        [vec![0, 1, 2], vec![3, 4, 5], vec![6]]
    );
}

#[test]
fn big_messages_go_by_the_bytes_in_order() {
    assert_eq!(
        cut(&[400, 400, 300, 10, 10, 900, 50], 20, 1_000),
        [vec![0, 1], vec![2, 3, 4], vec![5, 6]]
    );
}

#[test]
fn a_batch_may_hold_its_bytes_exactly() {
    assert_eq!(
        cut(&[500, 500, 1, 999, 1], 20, 1_000),
        [vec![0, 1], vec![2, 3], vec![4]]
    );
}

#[test]
fn a_message_bigger_than_a_batch_goes_alone() {
    assert_eq!(
        cut(&[10, 5_000, 20, 6_000], 20, 1_000),
        [vec![0], vec![1], vec![2], vec![3]]
    );
}

#[test]
fn a_size_not_known_counts_nothing() {
    assert_eq!(cut(&[0, 0, 0], 2, 1_000), [vec![0, 1], vec![2]]);
    assert_eq!(cut(&[], 2, 1_000), Vec::<Vec<usize>>::new());
}
