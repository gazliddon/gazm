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
        let mut warm = case.checked();
        for mode in ["cold", "cached"] {
            // Start after preparing the cached assembler. Only allocations
            // made during this operation contribute to its peak.
            let builder = dhat::Profiler::builder();
            let profiler = match std::env::var_os("GAZM_DHAT_DIR") {
                Some(dir) => builder
                    .file_name(
                        std::path::PathBuf::from(dir).join(format!("{}-{mode}.json", case.name)),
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
                .map(|file| file.node.iter().count())
                .sum();
            let root = asm.get_project_file().unwrap();
            let cloned = asm.token_store.tokens[&root].node.iter().count();
            let tree = &asm.asm_out.ast.as_ref().unwrap().tree;
            println!(
                "{}/{mode} allocations={} bytes={} peak={} frontend={nodes} root_clone={cloned} arena={} reachable={}",
                case.name,stats.total_blocks,stats.total_bytes,stats.max_bytes,tree.nodes().count(),tree.root().descendants().count()
            );
        }
        let (res, _, report) = messages::capture(|| warm.reassemble());
        res.unwrap();
        println!(
            "{} plan_entries={} inline_bytes={}",
            case.name,
            report.plan_entries,
            report.plan_entries * size_of::<PlanEntry>()
        );
    }
}
