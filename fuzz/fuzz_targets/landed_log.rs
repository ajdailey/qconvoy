#![no_main]

libfuzzer_sys::fuzz_target!(|data: &[u8]| qconvoy_core::fuzzing::landed_log(data));
