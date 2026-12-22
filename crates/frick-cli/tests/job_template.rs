//! Compile the worker template against the actual server API.
use frick_server::jobs::*;
use std::sync::Arc;

const INTERVAL: i64 = 60_000;

#[allow(clippy::upper_case_acronyms)]
mod generated {
    use super::*;
    include!("../src/starter/job.rs.in");
}

struct Targets;
impl RecurringTargets for Targets {
    fn resolve<'a>(
        &'a self,
        _: &'a frick_store::FrickStore,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = Result<Vec<RecurringTarget>, String>> + Send + 'a>,
    > {
        Box::pin(async { Ok(vec![RecurringTarget::tenant("test")]) })
    }
}

#[test]
fn schedule_explicitly_registered() {
    let mut handlers = JobHandlerRegistry::new();
    let spec = generated::JOBNAME::register(&mut handlers, Arc::new(Targets)).unwrap();
    let schedules = RecurringRegistry::new(vec![spec]).unwrap();
    assert_eq!(schedules.list()[0].interval_ms, INTERVAL);
    assert!(handlers.contains("JOBNAME"));
    assert!(generated::JOBNAME::register(&mut handlers, Arc::new(Targets)).is_err());
}
