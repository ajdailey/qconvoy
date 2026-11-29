#![no_main]

libfuzzer_sys::fuzz_target!(|data: &[u8]| qconvoy_proto::fuzzing::key_text(data));
