//! Validate the whole graph before starting any target. Release consumers
//! immediately after the last producer returns, including its output writes.
use super::{run_target, Opts, TargetResult};
use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicUsize, Ordering},
        OnceLock,
    },
};

struct Job {
    opts: Opts,
    consumers: Vec<usize>,
    producers: Vec<usize>,
    pending: AtomicUsize,
    result: OnceLock<TargetResult>,
}

pub(super) fn run(opts: Vec<Opts>) -> Result<Vec<TargetResult>, String> {
    let mut names = HashMap::new();
    let mut jobs = Vec::new();
    for target in opts {
        let name = target
            .target_name
            .as_deref()
            .ok_or("depends-on requires named targets")?;
        if names.insert(name.to_owned(), jobs.len()).is_some() {
            return Err(format!("Duplicate target '{name}'"));
        }
        jobs.push(Job {
            pending: AtomicUsize::new(target.depends_on.len()),
            opts: target,
            consumers: vec![],
            producers: vec![],
            result: OnceLock::new(),
        });
    }
    for i in 0..jobs.len() {
        for name in jobs[i].opts.depends_on.clone() {
            let Some(&p) = names.get(&name) else {
                return Err(format!(
                    "Target '{}' depends on unknown target '{name}'",
                    jobs[i].opts.target_name.as_deref().unwrap_or_default()
                ));
            };
            jobs[p].consumers.push(i);
            jobs[i].producers.push(p);
        }
    }
    let mut counts: Vec<_> = jobs.iter().map(|job| job.producers.len()).collect();
    let roots: Vec<_> = (0..jobs.len()).filter(|&i| counts[i] == 0).collect();
    let mut ready = roots.clone();
    while let Some(i) = ready.pop() {
        for &next in &jobs[i].consumers {
            counts[next] -= 1;
            if counts[next] == 0 {
                ready.push(next);
            }
        }
    }
    if let Some(i) = counts.iter().position(|&n| n != 0) {
        let mut path = Vec::new();
        let mut at = i;
        loop {
            if let Some(start) = path.iter().position(|&id| id == at) {
                path.push(at);
                let cycle = path[start..]
                    .iter()
                    .map(|&id: &usize| jobs[id].opts.target_name.as_deref().unwrap_or_default())
                    .collect::<Vec<_>>()
                    .join(" -> ");
                return Err(format!("Target dependency cycle: {cycle}"));
            }
            path.push(at);
            at = *jobs[at]
                .producers
                .iter()
                .find(|&&id| counts[id] != 0)
                .ok_or("Invalid dependency graph")?;
        }
    }
    rayon::scope(|scope| {
        for i in roots {
            schedule(scope, &jobs, i);
        }
    });
    jobs.into_iter()
        .map(|job| {
            job.result
                .into_inner()
                .ok_or_else(|| "Incomplete target graph".to_string())
        })
        .collect()
}

fn schedule<'a>(scope: &rayon::Scope<'a>, jobs: &'a [Job], i: usize) {
    scope.spawn(move |scope| {
        let job = &jobs[i];
        let failed = job
            .producers
            .iter()
            .find(|&&p| !matches!(jobs[p].result.get(), Some((_, Ok(()), _, _))));
        let result = if let Some(&p) = failed {
            let msg = format!(
                "Skipping '{}': dependency '{}' failed",
                job.opts.target_name.as_deref().unwrap_or_default(),
                jobs[p].opts.target_name.as_deref().unwrap_or_default()
            );
            (
                job.opts.clone(),
                Err(msg.into()),
                String::new(),
                Default::default(),
            )
        } else {
            run_target(job.opts.clone())
        };
        let _ = job.result.set(result);
        for &next in &job.consumers {
            if jobs[next].pending.fetch_sub(1, Ordering::AcqRel) == 1 {
                schedule(scope, jobs, next);
            }
        }
    });
}
