fn bad() {
    // ruleid: spawn-through-workers
    std::thread::spawn(|| {});
    // ruleid: spawn-through-workers
    let t = thread::Builder::new().name("x".into()).spawn(|| {});
}

fn good(workers: &Workers) {
    // ok: spawn-through-workers
    workers.spawn("task", |_| {});
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_test_thread() {
        // ok: spawn-through-workers
        std::thread::spawn(|| {});
    }
}
