//! Background job helpers.
//!
//! Device I/O blocks, so it must not run on GPUI's foreground thread or on its
//! shared background pool. [`spawn_job`] runs work on its own named OS thread
//! and streams progress and the result back into an entity.
//!
//! Threads are never killed. If the entity is dropped, progress and the result
//! are discarded and the thread runs to completion.
//!
//! Cancellation is cooperative. [`JobHandle::cancel`] only sets the
//! [`CancelToken`]; the job decides whether to look at it. Write jobs MUST
//! ignore the token: writes are non-cancellable by design.

use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::Hash;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use futures::StreamExt;
use futures::channel::mpsc;
use gpui::{Context, Task};

/// Cooperative cancellation flag shared between a job and its handle.
#[derive(Clone, Default, Debug)]
pub struct CancelToken(Arc<AtomicBool>);

impl CancelToken {
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }

    fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

/// Sends progress values from the worker thread. Cheap to clone.
pub struct Reporter<P>(Arc<dyn Fn(P) + Send + Sync>);

impl<P> Clone for Reporter<P> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<P> Reporter<P> {
    /// Reports one progress value. Never blocks; ignored if nobody listens.
    pub fn report(&self, value: P) {
        (self.0)(value);
    }
}

enum Msg<P, R> {
    Progress(P),
    Done(R),
}

/// Handle to a running job.
#[derive(Clone, Debug)]
pub struct JobHandle {
    token: CancelToken,
}

impl JobHandle {
    /// Sets the job's [`CancelToken`]. The job may ignore it.
    pub fn cancel(&self) {
        self.token.cancel();
    }

    pub fn is_cancelled(&self) -> bool {
        self.token.is_cancelled()
    }
}

/// The `Job` type: work taking a [`Reporter`] and a [`CancelToken`].
pub type Job<P, R> = Box<dyn FnOnce(Reporter<P>, CancelToken) -> R + Send + 'static>;

/// Runs `work` on a dedicated OS thread called `name`.
///
/// `on_progress` and `on_done` run on the foreground inside an update of the
/// entity behind `cx`, in order; `on_done` runs at most once, after every
/// progress value. If the thread cannot be created, or `work` panics, `on_done`
/// never runs.
pub fn spawn_job<T, P, R>(
    cx: &mut Context<T>,
    name: &str,
    work: impl FnOnce(Reporter<P>, CancelToken) -> R + Send + 'static,
    on_progress: impl Fn(&mut T, P, &mut Context<T>) + 'static,
    on_done: impl FnOnce(&mut T, R, &mut Context<T>) + 'static,
) -> JobHandle
where
    T: 'static,
    P: Send + 'static,
    R: Send + 'static,
{
    spawn_job_with(cx, name, thread_spawner, work, on_progress, on_done)
}

/// The real spawner: a named OS thread.
pub fn thread_spawner(name: &str, body: Box<dyn FnOnce() + Send>) {
    // A spawn failure drops `body`, which closes the channel; the job then
    // simply never reports.
    let _ = std::thread::Builder::new()
        .name(name.to_owned())
        .spawn(body);
}

/// Like [`spawn_job`] with an injectable thread spawner, so tests can run the
/// body synchronously or under their own control.
pub fn spawn_job_with<T, P, R>(
    cx: &mut Context<T>,
    name: &str,
    spawner: impl FnOnce(&str, Box<dyn FnOnce() + Send>),
    work: impl FnOnce(Reporter<P>, CancelToken) -> R + Send + 'static,
    on_progress: impl Fn(&mut T, P, &mut Context<T>) + 'static,
    on_done: impl FnOnce(&mut T, R, &mut Context<T>) + 'static,
) -> JobHandle
where
    T: 'static,
    P: Send + 'static,
    R: Send + 'static,
{
    let token = CancelToken::default();
    let (tx, mut rx) = mpsc::unbounded::<Msg<P, R>>();
    let worker_token = token.clone();
    let progress_tx = tx.clone();
    spawner(
        name,
        Box::new(move || {
            // Progress and result share one channel, so order is preserved.
            let reporter = Reporter(Arc::new(move |p| {
                let _ = progress_tx.unbounded_send(Msg::Progress(p));
            }));
            let result = work(reporter, worker_token);
            let _ = tx.unbounded_send(Msg::Done(result));
        }),
    );
    cx.spawn(async move |this, cx| {
        let mut on_done = Some(on_done);
        while let Some(msg) = rx.next().await {
            let step = match msg {
                Msg::Progress(p) => this.update(cx, |t, cx| on_progress(t, p, cx)),
                Msg::Done(r) => {
                    let f = on_done.take();
                    this.update(cx, |t, cx| {
                        if let Some(f) = f {
                            f(t, r, cx)
                        }
                    })
                }
            };
            if step.is_err() {
                break; // entity dropped: discard the rest
            }
        }
    })
    .detach();
    JobHandle { token }
}

/// "Latest wins" coalescing per key, for live controls.
///
/// A new request for a key cancels the pending one (sets its token) and
/// discards its progress and result, so only the newest value is applied.
/// The superseded thread still runs to completion.
pub struct Latest<K> {
    gens: Rc<RefCell<HashMap<K, (u64, JobHandle)>>>,
    next: u64,
}

impl<K> Default for Latest<K> {
    fn default() -> Self {
        Self {
            gens: Rc::default(),
            next: 0,
        }
    }
}

impl<K: Hash + Eq + Clone + 'static> Latest<K> {
    pub fn new() -> Self {
        Self::default()
    }

    /// True while a job for `key` is the current one and has not finished.
    pub fn is_pending(&self, key: &K) -> bool {
        self.gens.borrow().contains_key(key)
    }

    pub fn spawn<T, P, R>(
        &mut self,
        cx: &mut Context<T>,
        key: K,
        name: &str,
        work: impl FnOnce(Reporter<P>, CancelToken) -> R + Send + 'static,
        on_progress: impl Fn(&mut T, P, &mut Context<T>) + 'static,
        on_done: impl FnOnce(&mut T, R, &mut Context<T>) + 'static,
    ) -> JobHandle
    where
        T: 'static,
        P: Send + 'static,
        R: Send + 'static,
    {
        self.spawn_with(cx, key, name, thread_spawner, work, on_progress, on_done)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn spawn_with<T, P, R>(
        &mut self,
        cx: &mut Context<T>,
        key: K,
        name: &str,
        spawner: impl FnOnce(&str, Box<dyn FnOnce() + Send>),
        work: impl FnOnce(Reporter<P>, CancelToken) -> R + Send + 'static,
        on_progress: impl Fn(&mut T, P, &mut Context<T>) + 'static,
        on_done: impl FnOnce(&mut T, R, &mut Context<T>) + 'static,
    ) -> JobHandle
    where
        T: 'static,
        P: Send + 'static,
        R: Send + 'static,
    {
        self.next += 1;
        let id = self.next;
        let current = {
            let gens = self.gens.clone();
            let key = key.clone();
            move || gens.borrow().get(&key).is_some_and(|(g, _)| *g == id)
        };
        let progress_current = current.clone();
        let gens = self.gens.clone();
        let done_key = key.clone();
        let handle = spawn_job_with(
            cx,
            name,
            spawner,
            work,
            move |t, p, cx| {
                if progress_current() {
                    on_progress(t, p, cx)
                }
            },
            move |t, r, cx| {
                if current() {
                    gens.borrow_mut().remove(&done_key);
                    on_done(t, r, cx)
                }
            },
        );
        if let Some((_, old)) = self.gens.borrow_mut().insert(key, (id, handle.clone())) {
            old.cancel();
        }
        handle
    }
}

/// Default delay before a running job counts as pending.
pub const PENDING_DELAY: Duration = Duration::from_millis(200);

/// Pending indicator, mirroring `app/src/lib/pending.ts`.
///
/// Keep old content on screen while a job runs. [`Pending::is_pending`] turns
/// true only if the job is still running after the delay, so fast jobs never
/// flash. A newer `start` makes older ids stale.
pub struct Pending {
    delay: Duration,
    seq: u64,
    shared: Rc<PendingShared>,
    timer: Option<Task<()>>,
}

#[derive(Default)]
struct PendingShared {
    seq: std::cell::Cell<u64>,
    pending: std::cell::Cell<bool>,
}

impl Default for Pending {
    fn default() -> Self {
        Self::new(PENDING_DELAY)
    }
}

impl Pending {
    pub fn new(delay: Duration) -> Self {
        Self {
            delay,
            seq: 0,
            shared: Rc::default(),
            timer: None,
        }
    }

    pub fn is_pending(&self) -> bool {
        self.shared.pending.get()
    }

    /// Starts a request and returns its id. Earlier requests become stale.
    /// Notifies the entity when the indicator turns on.
    pub fn start<T: 'static>(&mut self, cx: &mut Context<T>) -> u64 {
        self.seq += 1;
        let id = self.seq;
        self.shared.seq.set(id);
        let shared = self.shared.clone();
        let delay = self.delay;
        self.timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(delay).await;
            if shared.seq.get() == id {
                shared.pending.set(true);
                this.update(cx, |_, cx| cx.notify()).ok();
            }
        }));
        id
    }

    /// Settles request `id`. Returns false if a newer request has started.
    pub fn finish<T: 'static>(&mut self, id: u64, cx: &mut Context<T>) -> bool {
        if id != self.seq {
            return false;
        }
        self.clear(cx);
        true
    }

    /// Invalidates every in-flight request and hides the indicator.
    pub fn cancel<T: 'static>(&mut self, cx: &mut Context<T>) {
        self.seq += 1;
        self.shared.seq.set(self.seq);
        self.clear(cx);
    }

    fn clear<T: 'static>(&mut self, cx: &mut Context<T>) {
        self.timer = None;
        if self.shared.pending.replace(false) {
            cx.notify();
        }
    }
}
