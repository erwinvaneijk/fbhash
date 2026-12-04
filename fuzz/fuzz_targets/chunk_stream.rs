// This file is part of fbhash
//
// Copyright (C) 2026 Erwin J. van Eijk
//
// Licensed under the EUPL, Version 1.2 or – as soon they will be approved by the European Commission - subsequent versions of the EUPL.
// You may not use this work except in compliance with the License.
// You may obtain a copy of the License at:
// https://joinup.ec.europa.eu/collection/eupl/eupl-text-eupl-12

//! Arbitrary bytes through the chunker: no panic, and one digest per 7-byte window.

#![no_main]

use fbhash::fbhash::chunker::ChunkIterator;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let windows = ChunkIterator::new(data).count();
    assert_eq!(windows, data.len().saturating_sub(6));
});
