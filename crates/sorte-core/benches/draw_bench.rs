use std::hint::black_box;

use criterion::{Criterion, criterion_group, criterion_main};
use rand::SeedableRng;
use rand::rngs::Xoshiro256PlusPlus;
use sorte_core::{Entry, ListDoc, draw, entries_from_lines};

fn weighted_list(count: usize) -> ListDoc {
    let mut doc = ListDoc::new("Bench");
    doc.entries =
        (0..count).map(|i| Entry { weight: ((i % 10) as u32) + 1, ..Entry::new(format!("Item {i}")) }).collect();
    doc
}

fn bench_draw(c: &mut Criterion) {
    let list_12 = weighted_list(12);
    let list_1000 = weighted_list(1000);
    let lines_1000: String = (0..1000).map(|i| format!("Voce {i}\n")).collect();
    let mut rng = Xoshiro256PlusPlus::seed_from_u64(0x504F_5254_4501);

    c.bench_function("draw_12_entries", |b| {
        b.iter(|| {
            let outcome = draw(black_box(&list_12), &mut rng).expect("draw 12");
            black_box(outcome)
        });
    });

    c.bench_function("draw_1000_weighted_entries", |b| {
        b.iter(|| {
            let outcome = draw(black_box(&list_1000), &mut rng).expect("draw 1000");
            black_box(outcome)
        });
    });

    c.bench_function("entries_from_lines_1000", |b| {
        b.iter(|| black_box(entries_from_lines(black_box(&lines_1000))));
    });
}

criterion_group!(benches, bench_draw);
criterion_main!(benches);
