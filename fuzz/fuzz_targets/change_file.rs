//! Parses arbitrary bytes as a change file. Change files arrive from other devices through a
//! shared or cloud folder, possibly truncated or corrupted, so parsing must never panic.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let _ = l10nkit_core::changefile::parse_change_file(data, "aaaaaaaaaaaa");
});
