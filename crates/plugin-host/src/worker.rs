//! A running plugin: an instance for its panels on a thread of its own (they answer at once even while actions run
//! for minutes), and a pool of instances for actions, so several run at once. Tickets are polled by the UI each frame.

use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::{Arc, Condvar, Mutex};

use wasmtime::component::Component;

use crate::manifest::Manifest;
use crate::runtime::{Activity, Capture, Instance, State};
use crate::{Error, Result};

/// How many actions of one plugin run at the same moment; more wait for one of them to finish (each instance may hold
/// up to a gigabyte of pictures).
pub const ACTIONS_AT_ONCE: usize = 8;

enum Job {
    Panel { id: String, values: String, reply: Sender<Result<String>> },
    Run { action: String, values: String, capture: Option<Capture>, run: u64, cancel_seen: u64, reply: Sender<Result<String>> },
}

/// An answer on its way.
pub struct Ticket {
    rx: Receiver<Result<String>>,
    run: u64,
}

impl Ticket {
    /// The answer once it's there (`None` while waiting).
    pub fn poll(&self) -> Option<Result<String>> {
        match self.rx.try_recv() {
            Ok(r) => Some(r),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err(Error::Runtime("the plugin stopped".into()))),
        }
    }

    /// Waits for the answer (tests, the control channel).
    pub fn wait(self) -> Result<String> {
        self.rx.recv().map_err(|_| Error::Runtime("the plugin stopped".into()))?
    }

    /// The action's run number (0 for a panel), for [`Activity::take_made`].
    pub fn run(&self) -> u64 {
        self.run
    }
}

type MakeState = Arc<dyn Fn() -> State + Send + Sync>;

/// Instances for actions: idle ones wait here; new ones start when all are busy, up to [`ACTIONS_AT_ONCE`].
struct Pool {
    name: String,
    component: Component,
    make: MakeState,
    /// Idle instances and how many there are in all.
    idle: Mutex<(Vec<Sender<Job>>, usize)>,
    freed: Condvar,
}

impl Pool {
    fn take(&self) -> Result<Sender<Job>> {
        let lost = || Error::Runtime("the plugin stopped".into());
        let mut g = self.idle.lock().map_err(|_| lost())?;
        loop {
            if let Some(w) = g.0.pop() {
                return Ok(w);
            }
            if g.1 < ACTIONS_AT_ONCE {
                g.1 += 1;
                let n = g.1;
                drop(g);
                let make = self.make.clone();
                return spawn(format!("{}-{n}", self.name), self.component.clone(), move || make()).inspect_err(|_| self.lost());
            }
            g = self.freed.wait(g).map_err(|_| lost())?;
        }
    }

    fn give(&self, w: Sender<Job>) {
        if let Ok(mut g) = self.idle.lock() {
            g.0.push(w);
        }
        self.freed.notify_one();
    }

    /// An instance that stopped: room for a new one.
    fn lost(&self) {
        if let Ok(mut g) = self.idle.lock() {
            g.1 = g.1.saturating_sub(1);
        }
        self.freed.notify_one();
    }

    /// Runs one job on an instance of the pool, waiting for one if all are busy.
    fn run(&self, job: impl FnOnce(Sender<Result<String>>) -> Job) -> Result<String> {
        let w = self.take()?;
        let (tx, rx) = mpsc::channel();
        if w.send(job(tx)).is_err() {
            self.lost();
            return Err(Error::Runtime("the plugin stopped".into()));
        }
        match rx.recv() {
            Ok(out) => {
                self.give(w);
                out
            }
            Err(_) => {
                self.lost();
                Err(Error::Runtime("the plugin stopped".into()))
            }
        }
    }
}

pub struct Loaded {
    pub manifest: Manifest,
    pub dir: PathBuf,
    pub activity: Arc<Activity>,
    panels: Sender<Job>,
    actions: Arc<Pool>,
}

fn spawn(name: String, component: Component, make: impl Fn() -> State + Send + 'static) -> Result<Sender<Job>> {
    let (tx, rx) = mpsc::channel::<Job>();
    let (ready_tx, ready_rx) = mpsc::channel::<Result<()>>();
    std::thread::Builder::new()
        .name(name)
        .spawn(move || {
            let mut inst = match Instance::new(&component, make()) {
                Ok(i) => {
                    let _ = ready_tx.send(Ok(()));
                    i
                }
                Err(e) => {
                    let _ = ready_tx.send(Err(e));
                    return;
                }
            };
            for job in rx {
                let (out, reply) = match job {
                    Job::Panel { id, values, reply } => (inst.panel(&id, &values), reply),
                    Job::Run { action, values, capture, run, cancel_seen, reply } => {
                        (inst.run(&action, &values, capture, run, cancel_seen), reply)
                    }
                };
                // After a trap (a panic, Cancel, a time limit) wasmtime won't enter that instance again: start a
                // fresh one, so the plugin keeps working. Its settings and secrets are on disk, so nothing is lost.
                if matches!(out, Err(Error::Trap(_) | Error::Cancelled))
                    || matches!(&out, Err(Error::Plugin(m)) if m.contains("took too long"))
                {
                    match Instance::new(&component, make()) {
                        Ok(i) => inst = i,
                        Err(e) => {
                            let _ = reply.send(Err(e));
                            return;
                        }
                    }
                }
                let _ = reply.send(out);
            }
        })
        .map_err(|e| Error::Runtime(e.to_string()))?;
    ready_rx.recv().map_err(|_| Error::Runtime("the plugin didn't start".into()))??;
    Ok(tx)
}

impl Loaded {
    pub fn start(manifest: Manifest, dir: PathBuf, component: Component, activity: Arc<Activity>) -> Result<Self> {
        let make: MakeState = {
            let (id, perms, dir, activity) = (manifest.id.clone(), manifest.permissions.clone(), dir.clone(), activity.clone());
            Arc::new(move || State::new(&id, perms.clone(), dir.clone(), activity.clone()))
        };
        let panels = {
            let make = make.clone();
            spawn(format!("plugin-{}-panels", manifest.id), component.clone(), move || make())?
        };
        // The first action instance starts now, so a plugin that can't start says so when it's added.
        let first = {
            let make = make.clone();
            spawn(format!("plugin-{}-actions-1", manifest.id), component.clone(), move || make())?
        };
        let actions = Arc::new(Pool {
            name: format!("plugin-{}-actions", manifest.id),
            component,
            make,
            idle: Mutex::new((vec![first], 1)),
            freed: Condvar::new(),
        });
        Ok(Self { manifest, dir, activity, panels, actions })
    }

    pub fn panel(&self, id: &str, values: &serde_json::Value) -> Ticket {
        let (reply, rx) = mpsc::channel();
        let _ = self.panels.send(Job::Panel { id: id.to_string(), values: values.to_string(), reply });
        Ticket { rx, run: 0 }
    }

    /// Starts an action. Several may run at once, each on an instance of its own; past [`ACTIONS_AT_ONCE`] they wait
    /// for one to finish.
    pub fn run(&self, action: &str, values: &serde_json::Value, capture: Option<Capture>) -> Ticket {
        let (reply, rx) = mpsc::channel();
        let run = self.activity.runs.fetch_add(1, Ordering::AcqRel) + 1;
        if capture.is_some() && !self.manifest.permissions.capture {
            let _ = reply.send(Err(Error::Plugin("this plugin didn't ask to see the view".into())));
            return Ticket { rx, run };
        }
        if self.activity.running.fetch_add(1, Ordering::AcqRel) == 0
            && let Ok(mut p) = self.activity.progress.lock()
        {
            *p = (-1.0, String::new());
        }
        // A Cancel pressed from now on stops this run; one pressed before doesn't.
        let cancel_seen = self.activity.cancel.load(Ordering::Acquire);
        let (pool, activity) = (self.actions.clone(), self.activity.clone());
        let (action, values) = (action.to_string(), values.to_string());
        let started = std::thread::Builder::new().name("plugin-run".into()).spawn(move || {
            let out = pool.run(|reply| Job::Run { action, values, capture, run, cancel_seen, reply });
            activity.running.fetch_sub(1, Ordering::AcqRel);
            let _ = reply.send(out);
        });
        if let Err(e) = started {
            self.activity.running.fetch_sub(1, Ordering::AcqRel);
            let (reply, rx) = mpsc::channel();
            let _ = reply.send(Err(Error::Runtime(format!("couldn't start the action: {e}"))));
            return Ticket { rx, run };
        }
        Ticket { rx, run }
    }

    /// True while any action runs.
    pub fn busy(&self) -> bool {
        self.activity.running.load(Ordering::Acquire) > 0
    }

    /// Stops every action running now (not ones started later).
    pub fn cancel(&self) {
        self.activity.cancel.fetch_add(1, Ordering::AcqRel);
    }
}
