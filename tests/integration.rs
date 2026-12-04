// This file is part of fbhash
//
// Copyright (C) 2025 Erwin J. van Eijk
//
// Licensed under the EUPL, Version 1.2 or – as soon they will be approved by the European Commission - subsequent versions of the EUPL.
// You may not use this work except in compliance with the License.
// You may obtain a copy of the License at:
// https://joinup.ec.europa.eu/collection/eupl/eupl-text-eupl-12

//! End-to-end tests of the `fbhash` command line: output format, flags and failure modes.
//! Error checks match stable substrings, never `Debug` renderings of error types.

use assert_cmd::prelude::*;
use predicates::prelude::*;
use predicates::str::contains;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use tempfile::tempdir;

const QUERY_FILE: &str = "testdata/testfile-yes.bin";

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn fbhash() -> Command {
    Command::cargo_bin("fbhash").expect("the fbhash binary is built")
}

/// Index `corpus` in JSON format into `dir`; returns the state and database paths.
fn index(dir: &Path, corpus: &Path) -> (PathBuf, PathBuf) {
    let state = dir.join("state.json");
    let database = dir.join("database.json");
    fbhash()
        .arg("index")
        .arg("--state")
        .arg(&state)
        .arg("--database")
        .arg(&database)
        .arg(corpus)
        .assert()
        .success();
    (state, database)
}

/// A `query` command for `file` against the given state and database.
fn query(state: &Path, database: &Path, file: &str) -> Command {
    let mut command = fbhash();
    command
        .arg("query")
        .arg("--state")
        .arg(state)
        .arg("--database")
        .arg(database)
        .arg(file);
    command
}

/// The exact `query` output for `QUERY_FILE` against an index of `testdata`, with
/// `results` as (score, file name) pairs. Stored names use the platform separator.
fn expected_query_output(results: &[(&str, &str)]) -> String {
    let mut output = format!(
        "Similarities for {}\nResults: {}\n",
        QUERY_FILE,
        results.len()
    );
    for (score, name) in results {
        let stored = Path::new("testdata").join(name);
        output.push_str(&format!(
            "{} => ({}) {}\n",
            QUERY_FILE,
            score,
            stored.display()
        ));
    }
    output.push('\n');
    output
}

#[test]
fn test_query_output_format() -> TestResult {
    let dir = tempdir()?;
    let (state, database) = index(dir.path(), Path::new("testdata"));

    query(&state, &database, QUERY_FILE)
        .assert()
        .success()
        .stdout(expected_query_output(&[
            ("0.9999999999999999", "testfile-yes.bin"),
            ("0", "testfile-zero.bin"),
            ("0", "testfile-zero-length"),
        ]));
    Ok(())
}

#[test]
fn test_quiet_index_prints_nothing() -> TestResult {
    let dir = tempdir()?;

    fbhash()
        .arg("--quiet")
        .arg("index")
        .arg("--state")
        .arg(dir.path().join("state.json"))
        .arg("--database")
        .arg(dir.path().join("database.json"))
        .arg("testdata")
        .assert()
        .success()
        .stdout("");
    Ok(())
}

#[test]
fn test_reading_binary_files_as_json_fails() -> TestResult {
    let dir = tempdir()?;
    let state = dir.path().join("state.bin");
    let database = dir.path().join("database.bin");
    fbhash()
        .arg("--binary")
        .arg("index")
        .arg("--state")
        .arg(&state)
        .arg("--database")
        .arg(&database)
        .arg("testdata")
        .assert()
        .success();

    query(&state, &database, QUERY_FILE)
        .assert()
        .failure()
        .stderr(contains("Error:").and(contains("InvalidData")));
    Ok(())
}

#[test]
fn test_query_for_missing_file_fails_without_panicking() -> TestResult {
    let dir = tempdir()?;
    let (state, database) = index(dir.path(), Path::new("testdata"));
    let missing = dir.path().join("does-not-exist.bin");

    query(&state, &database, &missing.to_string_lossy())
        .assert()
        .failure()
        .stderr(
            contains("NotFound")
                .and(contains("does-not-exist.bin"))
                .and(contains("panicked").not()),
        );
    Ok(())
}

#[test]
fn test_query_with_missing_state_file_names_it() -> TestResult {
    let dir = tempdir()?;
    let (_state, database) = index(dir.path(), Path::new("testdata"));

    query(
        &dir.path().join("missing-state.json"),
        &database,
        QUERY_FILE,
    )
    .assert()
    .failure()
    .stderr(contains("NotFound").and(contains("missing-state.json")));
    Ok(())
}

#[test]
fn test_query_with_missing_database_file_names_it() -> TestResult {
    let dir = tempdir()?;
    let (state, database) = index(dir.path(), Path::new("testdata"));
    fs::remove_file(&database)?;

    query(&state, &database, QUERY_FILE)
        .assert()
        .failure()
        .stderr(contains("NotFound").and(contains("database.json")));
    Ok(())
}

#[test]
fn test_index_of_missing_path_names_it() -> TestResult {
    let dir = tempdir()?;

    fbhash()
        .arg("index")
        .arg("--state")
        .arg(dir.path().join("state.json"))
        .arg("--database")
        .arg(dir.path().join("database.json"))
        .arg(dir.path().join("no-such-directory"))
        .assert()
        .failure()
        .stderr(contains("NotFound").and(contains("no-such-directory")));
    Ok(())
}

#[test]
fn test_json_and_binary_flags_conflict() -> TestResult {
    fbhash()
        .args(["--json", "--binary", "query", QUERY_FILE])
        .assert()
        .failure()
        .stderr(contains("cannot be used with"));
    Ok(())
}

#[test]
fn test_missing_subcommand_is_rejected() -> TestResult {
    fbhash()
        .assert()
        .failure()
        .stderr(contains("requires a subcommand"));
    Ok(())
}

#[test]
fn test_unknown_subcommand_is_rejected() -> TestResult {
    fbhash()
        .arg("compare")
        .assert()
        .failure()
        .stderr(contains("unrecognized subcommand"));
    Ok(())
}

#[test]
fn test_help_describes_the_subcommands() -> TestResult {
    fbhash().arg("--help").assert().success().stdout(
        contains("Find near duplicates of files")
            .and(contains("index"))
            .and(contains("query")),
    );
    Ok(())
}

#[test]
fn test_version_matches_cargo_toml() -> TestResult {
    fbhash()
        .arg("--version")
        .assert()
        .success()
        .stdout(format!("fbhash {}\n", env!("CARGO_PKG_VERSION")));
    Ok(())
}

#[test]
fn test_number_of_results_defaults_to_five() -> TestResult {
    let dir = tempdir()?;
    let corpus = dir.path().join("corpus");
    fs::create_dir(&corpus)?;
    for index in 0..7 {
        fs::write(
            corpus.join(format!("file-{}.txt", index)),
            format!("file number {}", index),
        )?;
    }
    let (state, database) = index(dir.path(), &corpus);
    let query_file = corpus.join("file-0.txt");

    query(&state, &database, &query_file.to_string_lossy())
        .assert()
        .success()
        .stdout(contains("Results: 5\n"));
    Ok(())
}

#[test]
fn test_zero_results_requested_gives_none() -> TestResult {
    let dir = tempdir()?;
    let (state, database) = index(dir.path(), Path::new("testdata"));

    query(&state, &database, QUERY_FILE)
        .arg("-n=0")
        .assert()
        .success()
        .stdout(expected_query_output(&[]));
    Ok(())
}

#[test]
fn test_more_results_requested_than_indexed_gives_all() -> TestResult {
    let dir = tempdir()?;
    let (state, database) = index(dir.path(), Path::new("testdata"));

    query(&state, &database, QUERY_FILE)
        .arg("-n=100")
        .assert()
        .success()
        .stdout(contains("Results: 3\n"));
    Ok(())
}

#[test]
fn test_repeated_number_flag_is_rejected() -> TestResult {
    let dir = tempdir()?;
    let (state, database) = index(dir.path(), Path::new("testdata"));

    query(&state, &database, QUERY_FILE)
        .args(["-n", "2", "-n", "3"])
        .assert()
        .failure()
        .stderr(contains("cannot be used multiple times"));
    Ok(())
}

#[test]
#[cfg(unix)]
fn test_unreadable_file_is_skipped_with_a_warning() -> TestResult {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempdir()?;
    let corpus = dir.path().join("corpus");
    fs::create_dir(&corpus)?;
    fs::write(corpus.join("readable.txt"), "some readable content")?;
    let locked = corpus.join("locked.txt");
    fs::write(&locked, "content nobody may read")?;
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000))?;
    if fs::read(&locked).is_ok() {
        // Running as root: permissions are not enforced, so there is nothing to test.
        return Ok(());
    }
    let state = dir.path().join("state.json");
    let database = dir.path().join("database.json");

    let assert = fbhash()
        .arg("index")
        .arg("--state")
        .arg(&state)
        .arg("--database")
        .arg(&database)
        .arg(&corpus)
        .assert();
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o644))?;

    assert
        .success()
        .stderr(contains("Warning: skipping").and(contains("locked.txt")));
    let database_contents = fs::read_to_string(&database)?;
    assert!(database_contents.contains("readable.txt"));
    assert!(!database_contents.contains("locked.txt"));
    Ok(())
}
