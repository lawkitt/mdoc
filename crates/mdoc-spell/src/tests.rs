use super::*;

fn speller() -> Speller {
    Speller::load(Options::default())
}

#[test]
#[ignore = "spelling cold/warm cache timings; run serially on an idle machine"]
fn spelling_cache_performance() {
    use std::time::Instant;
    let s = speller();
    for repeated in [true, false] {
        let text = if repeated {
            "The parties agree to the terms of this contract.\n".repeat(10_000)
        } else {
            (0..10_000)
                .map(|i| format!("The parties agree to the terms of this contract {i}.\n"))
                .collect()
        };
        let mut cache = LineCache::default();
        let start = Instant::now();
        let found = s.check_cached(&text, Exclusions::default(), &mut cache);
        let cold_ms = start.elapsed().as_secs_f64() * 1000.;
        let mut warm = Vec::new();
        for _ in 0..5 {
            let start = Instant::now();
            assert_eq!(
                s.check_cached(&text, Exclusions::default(), &mut cache),
                found
            );
            warm.push(start.elapsed().as_secs_f64() * 1000.);
        }
        warm.sort_by(f64::total_cmp);
        eprintln!(
            "SPELL_PERF repeated={repeated} bytes={} cold_ms={cold_ms:.3} warm_median_ms={:.3}",
            text.len(),
            warm[2]
        );
    }
}
