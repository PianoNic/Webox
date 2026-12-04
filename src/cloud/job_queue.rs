//! The cloud thread's job queue with a call lane: call requests (answer, decline, hang up, mute, dial, ...) and Locus events
//! never wait behind other queued work (history pages, images, directory lookups, presence events). Among themselves they
//! keep their order (an incoming call's Locus event before its answer, a camera choice before the answer it belongs to),
//! and so does everything else. A job that is already running is not interrupted.
use super::{Job, Req};
use std::collections::VecDeque;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::Duration;

/// Whether a job goes in the call lane.
pub(super) fn urgent(j: &Job) -> bool { matches!(j, Job::Ui(Req::Call(_)) | Job::Locus(_)) }

pub(super) struct JobQueue { rx: Receiver<Job>, held: VecDeque<Job> }

impl JobQueue {
    pub(super) fn new(rx: Receiver<Job>) -> Self { JobQueue { rx, held: VecDeque::new() } }

    /// Moves everything that arrived meanwhile out of the channel.
    fn drain(&mut self) { while let Ok(j) = self.rx.try_recv() { self.held.push_back(j); } }

    /// A call-lane job is waiting (the job loop's periodic work waits for it).
    pub(super) fn urgent_waiting(&mut self) -> bool { self.drain(); self.held.iter().any(urgent) }

    /// How many jobs wait.
    pub(super) fn waiting(&self) -> usize { self.held.len() }

    /// The next job: the oldest call-lane job, else the oldest other one; waits up to `wait` when nothing is queued.
    pub(super) fn next(&mut self, wait: Duration) -> Result<Job, RecvTimeoutError> {
        self.drain();
        if let Some(j) = self.held.iter().position(urgent).and_then(|i| self.held.remove(i)) { return Ok(j); }
        if let Some(j) = self.held.pop_front() { return Ok(j); }
        self.rx.recv_timeout(wait)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cloud::locus::CallReq;
    use std::sync::mpsc::channel;

    fn page(id: &str) -> Job { Job::Ui(Req::Messages(id.into())) }
    fn hang_up() -> Job { Job::Ui(Req::Call(CallReq::HangUp)) }

    fn tag(j: &Job) -> String {
        match j {
            Job::Ui(Req::Call(CallReq::Answer(_))) => "answer".into(),
            Job::Ui(Req::Call(CallReq::HangUp)) => "hangup".into(),
            Job::Ui(Req::Call(CallReq::Mute(m))) => format!("mute {m}"),
            Job::Ui(Req::Messages(id)) | Job::Ui(Req::MessagesBefore(id)) | Job::Ui(Req::FullImage(id)) => id.clone(),
            Job::Ui(Req::DirectorySearch(q)) => q.clone(),
            Job::Locus(v) => v["eventType"].as_str().unwrap_or("").to_string(),
            _ => "other".into(),
        }
    }

    #[test]
    fn a_call_request_is_taken_before_queued_slow_requests() {
        let (tx, rx) = channel();
        let mut q = JobQueue::new(rx);
        for j in [Job::Ui(Req::MessagesBefore("history".into())), Job::Ui(Req::FullImage("image".into())), Job::Ui(Req::DirectorySearch("lookup".into())),
            Job::Ui(Req::Call(CallReq::Answer(Default::default()))), Job::Ui(Req::Messages("page".into()))] { tx.send(j).unwrap(); }
        assert!(q.urgent_waiting());
        let order: Vec<String> = (0..5).map(|_| tag(&q.next(Duration::ZERO).unwrap())).collect();
        assert_eq!(order, ["answer", "history", "image", "lookup", "page"], "the answer first, the rest in their order");
        assert!(!q.urgent_waiting());
        assert!(q.next(Duration::from_millis(1)).is_err(), "empty: waits, then times out");
    }

    #[test]
    fn call_jobs_keep_their_order_among_themselves() {
        let (tx, rx) = channel();
        let mut q = JobQueue::new(rx);
        for j in [Job::Ui(Req::Messages("page".into())), Job::Locus(serde_json::json!({"eventType": "locus.difference"})),
            Job::Ui(Req::Call(CallReq::Mute(true))), Job::Ui(Req::FullImage("image".into())), Job::Ui(Req::Call(CallReq::Answer(Default::default()))),
            Job::Ui(Req::Call(CallReq::Mute(false))), Job::Ui(Req::Call(CallReq::HangUp))] { tx.send(j).unwrap(); }
        let order: Vec<String> = (0..7).map(|_| tag(&q.next(Duration::ZERO).unwrap())).collect();
        assert_eq!(order, ["locus.difference", "mute true", "answer", "mute false", "hangup", "page", "image"]);
    }

    #[test]
    fn a_call_request_arriving_later_still_overtakes_held_work() {
        let (tx, rx) = channel();
        let mut q = JobQueue::new(rx);
        for id in ["a", "b"] { tx.send(page(id)).unwrap(); }
        assert_eq!(tag(&q.next(Duration::ZERO).unwrap()), "a");
        assert_eq!(q.waiting(), 1);
        tx.send(hang_up()).unwrap();
        assert_eq!(tag(&q.next(Duration::ZERO).unwrap()), "hangup");
        assert_eq!(tag(&q.next(Duration::ZERO).unwrap()), "b");
    }
}
