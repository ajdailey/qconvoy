use std::process;

fn bad(code: i32) {
    // ruleid: no-process-exit
    std::process::exit(code);
}

fn also_bad() {
    // ruleid: no-process-exit
    process::exit(1);
}

fn good() -> std::process::ExitCode {
    // ok: no-process-exit
    std::process::ExitCode::from(1)
}
