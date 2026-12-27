mod common;

use gazm::{
    assembler::{Assembler, PlanEntry},
    frontend::{AstNodeKind, Node},
    messages,
};
use std::mem::size_of;

#[global_allocator]
static ALLOC: dhat::Alloc = dhat::Alloc;

fn main() {
    println!(
        "sizes Node={} AstNodeKind={} PlanEntry={}",
        size_of::<Node>(),
        size_of::<AstNodeKind>(),
        size_of::<PlanEntry>()
    );
    for case in common::cases() {
        let name = case.benchmark_name();
        println!("{name} frontend threads={}", case.threads());
        let mut warm = case.checked();
        for mode in ["cold", "cached"] {
            // Start after preparing the cached assembler. Only allocations
            // made during this operation contribute to its peak.
            let builder = dhat::Profiler::builder();
            let profiler = match std::env::var_os("GAZM_DHAT_DIR") {
                Some(dir) => builder
                    .file_name(
                        std::path::PathBuf::from(dir)
                            .join(format!("{}-{mode}.json", name.replace('/', "-"))),
                    )
                    .build(),
                None => builder.testing().build(),
            };
            let mut fresh;
            let asm = if mode == "cold" {
                fresh = Assembler::new(case.opts.clone()).unwrap();
                fresh.assemble().unwrap();
                &mut fresh
            } else {
                warm.reassemble().unwrap();
                &mut warm
            };
            let stats = dhat::HeapStats::get();
            drop(profiler);
            case.verify(asm);
            let nodes: usize = asm
                .token_store
                .tokens
                .values()
                .map(|file| file.tree.nodes().len())
                .sum();
            let syntax_bytes: usize = asm
                .token_store
                .tokens
                .values()
                .map(|file| file.tree.arena_bytes())
                .sum();
            let tree = &asm.asm_out.ast.as_ref().unwrap().tree;
            println!(
                "{}/{mode} allocations={} bytes={} peak={} frontend={nodes} arena={} reachable={} syntax_bytes={syntax_bytes} view_bytes={}",
                name,stats.total_blocks,stats.total_bytes,stats.max_bytes,tree.nodes().count(),tree.root().descendants().count(),tree.arena_bytes()
            );
        }
        let (res, _, report) = messages::capture(|| warm.reassemble());
        res.unwrap();
        println!(
            "{} plan_entries={} inline_bytes={}",
            name,
            report.plan_entries,
            report.plan_entries * size_of::<PlanEntry>()
        );
    }
}
