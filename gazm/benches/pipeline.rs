mod common;
use criterion::{criterion_group, criterion_main, Criterion};
use gazm::assembler::Assembler;

fn pipeline(c: &mut Criterion) {
    let mut output =
        std::env::var_os("GAZM_PHASES").map(|path| std::fs::File::create_new(path).unwrap());
    let batch = std::env::var_os("GAZM_BENCH_BATCH").is_some();
    for mut case in common::cases() {
        case.opts.skip_lookup = batch;
        let mut name = case.benchmark_name();
        if batch {
            name.push_str("/batch");
        }
        let threads = case.threads();
        eprintln!("{name} frontend threads={threads}");
        let mut cached = case.checked();
        if let Some(out) = &mut output {
            // Separate diagnostic samples, outside Criterion's timed loops.
            for _ in 0..21 {
                for mode in ["cold", "cached"] {
                    let mut fresh;
                    let asm = if mode == "cold" {
                        fresh = Assembler::new(case.opts.clone()).unwrap();
                        &mut fresh
                    } else {
                        &mut cached
                    };
                    let (res, _, report) = gazm::messages::capture(|| {
                        if mode == "cold" {
                            asm.assemble()
                        } else {
                            asm.reassemble()
                        }
                    });
                    res.unwrap();
                    case.verify(asm);
                    let ms = report
                        .stages
                        .iter()
                        .map(|(key, t)| (key.as_str(), t.as_secs_f64() * 1000.))
                        .chain(
                            report
                                .phases
                                .iter()
                                .map(|(&key, t)| (key, t.as_secs_f64() * 1000.)),
                        )
                        .collect::<std::collections::BTreeMap<_, _>>();
                    use std::io::Write;
                    #[cfg(feature = "eval-profile")]
                    let eval_calls = Some(report.eval_calls);
                    #[cfg(not(feature = "eval-profile"))]
                    let eval_calls: Option<usize> = None;
                    let record = serde_json::json!({
                        "eval_calls": eval_calls,
                        "case": name,
                        "frontend": if case.opts.no_async { "serial" } else { "rayon" },
                        "threads": threads,
                        "mode": mode,
                        "ms": ms,
                        "entries": report.plan_entries,
                        "hits": report.token_cache_hits,
                        "misses": report.token_cache_misses,
                    });
                    writeln!(out, "{record}").unwrap();
                }
            }
        }
        c.bench_function(&format!("{name}/cold"), |b| {
            b.iter(|| {
                let mut asm = Assembler::new(case.opts.clone()).unwrap();
                asm.assemble().unwrap();
                std::hint::black_box(&asm.asm_out);
            });
        });
        c.bench_function(&format!("{name}/cached"), |b| {
            b.iter(|| {
                cached.reassemble().unwrap();
                std::hint::black_box(&cached.asm_out);
            });
        });
        case.verify(&cached);
        // Alternate a harmless in-memory edit to the same leaf. Include cache
        // validation and reparsing in the timed rebuild, never write the source.
        let root = cached.get_project_file().unwrap();
        let leaf = cached
            .token_store
            .tokens
            .iter()
            .filter(|(path, file)| **path != root && file.get_includes().is_empty())
            .map(|(path, _)| path.clone())
            .min();
        if let Some(path) = leaf {
            let original = cached
                .sources()
                .get_source(&path)
                .unwrap()
                .1
                .get_entire_source()
                .to_owned();
            let edited = format!("{original}\n");
            let mut toggle = false;
            let mut rebuild = || {
                toggle = !toggle;
                cached
                    .sources_mut()
                    .replace_source_file(&path, if toggle { &edited } else { &original })
                    .unwrap();
                cached.assemble().unwrap();
                std::hint::black_box(&cached.asm_out);
            };
            rebuild();
            c.bench_function(&format!("{name}/edit"), |b| b.iter(&mut rebuild));
            case.verify(&cached);
        }
    }
}

criterion_group!(benches, pipeline);
criterion_main!(benches);
