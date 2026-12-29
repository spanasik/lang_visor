use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

struct Frame {
    name: &'static str,
    start: Instant,
    child_ns: u64,
}

thread_local! {
    static ENABLED: Cell<bool> = const { Cell::new(false) };
    static STACK: RefCell<Vec<Frame>> = const { RefCell::new(Vec::new()) };
}

static TOTALS: OnceLock<Mutex<HashMap<String, u64>>> = OnceLock::new();

pub fn init() {
    ENABLED.with(|e| e.set(true));
}

pub fn enabled() -> bool {
    ENABLED.with(|e| e.get())
}

pub struct Guard {
    active: bool,
}

pub fn scope(name: &'static str) -> Guard {
    if !enabled() {
        return Guard { active: false };
    }
    STACK.with(|s| {
        s.borrow_mut().push(Frame {
            name,
            start: Instant::now(),
            child_ns: 0,
        });
    });
    Guard { active: true }
}

impl Drop for Guard {
    fn drop(&mut self) {
        if !self.active {
            return;
        }
        let (key, exclusive) = STACK.with(|s| {
            let mut stack = s.borrow_mut();
            let frame = stack.pop().expect("profiling stack underflow");
            let elapsed = frame.start.elapsed().as_nanos().min(u64::MAX as u128) as u64;
            let exclusive = elapsed.saturating_sub(frame.child_ns);
            if let Some(parent) = stack.last_mut() {
                parent.child_ns = parent.child_ns.saturating_add(elapsed);
            }
            let mut key = String::new();
            for f in stack.iter() {
                key.push_str(f.name);
                key.push(';');
            }
            key.push_str(frame.name);
            (key, exclusive)
        });
        if exclusive > 0 {
            let map = TOTALS.get_or_init(|| Mutex::new(HashMap::new()));
            let mut map = map.lock().expect("profiling totals mutex");
            *map.entry(key).or_insert(0) += exclusive;
        }
    }
}

pub fn write_folded(path: &Path) -> std::io::Result<()> {
    let map = TOTALS.get_or_init(|| Mutex::new(HashMap::new()));
    let map = map.lock().expect("profiling totals mutex");
    let mut rows: Vec<(&String, &u64)> = map.iter().filter(|(_, &v)| v > 0).collect();
    rows.sort_by(|a, b| a.0.cmp(b.0));
    let file = File::create(path)?;
    let mut out = BufWriter::new(file);
    for (k, &v) in rows {
        writeln!(out, "{k} {v}")?;
    }
    out.flush()?;
    Ok(())
}
