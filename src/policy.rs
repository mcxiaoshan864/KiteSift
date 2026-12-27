//! Scheduling and bandwidth accounting shared by the GUI and engine example.
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant};

struct Route {
    speed: f64,
    busy: usize,
    failures: u32,
    retry_after: Instant,
}

pub(super) struct Scheduler {
    routes: Vec<Route>,
    limit: usize,
    max: usize,
    successes: usize,
    warmup: bool,
}

impl Scheduler {
    pub fn new(speeds: impl Iterator<Item = f64>, max: usize) -> Self {
        let routes = speeds
            .map(|speed| Route {
                speed: speed.max(1.),
                busy: 0,
                failures: 0,
                retry_after: Instant::now(),
            })
            .collect();
        Self {
            routes,
            limit: max.min(4),
            max,
            successes: 0,
            warmup: true,
        }
    }

    pub fn limit(&self) -> usize {
        self.limit
    }

    pub fn pick(&mut self, previous: Option<usize>, tail: bool) -> usize {
        let now = Instant::now();
        let best = self
            .routes
            .iter()
            .filter(|r| r.retry_after <= now)
            .map(|r| r.speed)
            .fold(0., f64::max);
        let score = |i: usize, r: &Route| {
            let available = r.retry_after <= now;
            let fast = r.speed >= best * if tail { 0.5 } else { 0.10 };
            let rate = r.speed / (1 + r.busy) as f64 / (1 + r.failures) as f64;
            (available, Some(i) != previous, fast, rate as u64)
        };
        let (i, _) = self
            .routes
            .iter()
            .enumerate()
            .max_by_key(|(i, r)| score(*i, r))
            .unwrap();
        self.routes[i].busy += 1;
        i
    }

    pub fn finish(&mut self, i: usize, speed: Option<f64>) {
        let r = &mut self.routes[i];
        r.busy -= 1;
        if let Some(speed) = speed {
            r.speed = r.speed * 0.65 + speed.max(1.) * 0.35;
            r.failures = r.failures.saturating_sub(1);
            self.successes += 1;
            if self.successes >= self.limit {
                // Grow by rounds of verified blocks, not by timer. Any failure
                // permanently switches this transfer back to additive recovery.
                let step = if self.warmup { self.limit.min(4) } else { 1 };
                self.limit = (self.limit + step).min(self.max);
                self.successes = 0;
            }
        } else {
            r.failures = (r.failures + 1).min(5);
            r.retry_after = Instant::now() + Duration::from_secs(1 << r.failures);
            self.warmup = false;
            self.limit = self.limit.div_ceil(2);
            self.successes = 0;
        }
    }
}

// At most one 128 KiB read of burst credit. Charge both buckets together,
// never reserve future capacity for workers which might be cancelled.
struct Bucket {
    rate: u64,
    credit: f64,
    last: Option<Instant>,
}

pub struct Limiter(Mutex<Bucket>);
static GLOBAL: Limiter = Limiter::new();

impl Bucket {
    fn refill(&mut self, now: Instant) {
        if let Some(last) = self.last {
            self.credit = (self.credit + now.duration_since(last).as_secs_f64() * self.rate as f64)
                .min(131072.);
        }
        self.last = Some(now);
    }
    fn delay(&self, size: f64) -> f64 {
        if self.rate == 0 {
            0.
        } else {
            (size - self.credit).max(0.) / self.rate as f64
        }
    }
}

impl Limiter {
    pub const fn new() -> Self {
        Self(Mutex::new(Bucket {
            rate: 0,
            credit: 0.,
            last: None,
        }))
    }
    pub fn set(&self, mib: u64) {
        let mut b = self.0.lock().unwrap();
        b.rate = mib.min(10240) << 20;
        b.credit = 0.;
        b.last = Some(Instant::now());
    }
    pub fn get(&self) -> u64 {
        self.0.lock().unwrap().rate >> 20
    }
    pub fn wait(&self, size: usize, stopped: &impl Fn() -> bool) -> bool {
        let size = size as f64;
        while !stopped() {
            let delay = {
                let mut global = GLOBAL.0.lock().unwrap();
                let mut local = self.0.lock().unwrap();
                let now = Instant::now();
                global.refill(now);
                local.refill(now);
                let wait = global.delay(size).max(local.delay(size));
                if wait == 0. {
                    if global.rate > 0 {
                        global.credit -= size;
                    }
                    if local.rate > 0 {
                        local.credit -= size;
                    }
                    return true;
                }
                wait
            };
            thread::sleep(Duration::from_secs_f64(delay.clamp(0.001, 0.05)));
        }
        false
    }
}

pub fn global_limit(mib: u64) {
    GLOBAL.set(mib);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scheduling_prefers_fast_sources_and_backs_off() {
        let mut s = Scheduler::new([1000., 400., 20.].into_iter(), 8);
        for _ in 0..4 {
            let i = s.pick(None, true);
            assert_eq!(i, 0);
            s.finish(i, Some(1000.));
        }
        assert_eq!(s.limit(), 8);
        let i = s.pick(None, false);
        s.finish(i, None);
        assert_eq!(s.limit(), 4);
        assert_eq!(s.pick(Some(i), false), 1);
    }
    #[test]
    fn ramp_respects_cap_and_recovers_conservatively() {
        let mut s = Scheduler::new([1024.].into_iter(), 10);
        for _ in 0..12 {
            let i = s.pick(None, false);
            s.finish(i, Some(1024.));
        }
        assert_eq!(s.limit(), 10);
        let i = s.pick(None, false);
        s.finish(i, None);
        assert_eq!(s.limit(), 5);
        for _ in 0..5 {
            let i = s.pick(None, false);
            s.finish(i, Some(1024.));
        }
        assert_eq!(s.limit(), 6);
    }

    #[test]
    fn rate_credit_is_bounded_and_interruptible() {
        let l = Limiter::new();
        l.set(1);
        let mut b = l.0.lock().unwrap();
        let now = b.last.unwrap();
        b.refill(now + Duration::from_millis(50));
        assert!((b.delay(131072.) - 0.075).abs() < 0.0001);
        b.refill(now + Duration::from_secs(2));
        assert_eq!(b.credit, 131072.);
        drop(b);
        assert!(!l.wait(4096, &|| true));
    }
}
