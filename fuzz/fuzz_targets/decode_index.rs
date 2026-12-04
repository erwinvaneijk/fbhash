// This file is part of fbhash
//
// Copyright (C) 2026 Erwin J. van Eijk
//
// Licensed under the EUPL, Version 1.2 or – as soon they will be approved by the European Commission - subsequent versions of the EUPL.
// You may not use this work except in compliance with the License.
// You may obtain a copy of the License at:
// https://joinup.ec.europa.eu/collection/eupl/eupl-text-eupl-12

//! Arbitrary bytes as a state or a database file, in JSON or postcard, through the real
//! reader: it may return any error, but must not panic or exhaust memory.

#![no_main]

use std::fs;
use std::sync::OnceLock;

use fbhash::fbhash::index::index_paths;
use fbhash::fbhash::query::open_state_and_database;
use fbhash::fbhash::utils::{Configuration, OutputFormat};
use libfuzzer_sys::fuzz_target;
use tempfile::TempDir;

/// A directory holding a valid index of no files in each format, so one of the two files
/// can stay valid while the other is fuzzed.
fn workspace() -> &'static TempDir {
    static WORKSPACE: OnceLock<TempDir> = OnceLock::new();
    WORKSPACE.get_or_init(|| {
        let dir = tempfile::tempdir().expect("create the fuzzing directory");
        let empty = dir.path().join("empty");
        fs::create_dir(&empty).expect("create the empty corpus");
        for (format, extension) in [(OutputFormat::Json, "json"), (OutputFormat::Binary, "bin")] {
            index_paths(
                &[&empty],
                &dir.path().join(format!("state.{}", extension)),
                &dir.path().join(format!("database.{}", extension)),
                &Configuration::new(format, true),
            )
            .expect("index the empty corpus");
        }
        dir
    })
}

fuzz_target!(|input: (bool, bool, &[u8])| {
    let (binary, fuzz_state, bytes) = input;
    let dir = workspace().path();
    let (format, extension) = if binary {
        (OutputFormat::Binary, "bin")
    } else {
        (OutputFormat::Json, "json")
    };
    let fuzzed = dir.join("fuzzed");
    fs::write(&fuzzed, bytes).expect("write the fuzzed file");
    let state = dir.join(format!("state.{}", extension));
    let database = dir.join(format!("database.{}", extension));
    let (state, database) = if fuzz_state {
        (fuzzed, database)
    } else {
        (state, fuzzed)
    };

    let _ = open_state_and_database(&state, &database, &Configuration::new(format, true));
});
