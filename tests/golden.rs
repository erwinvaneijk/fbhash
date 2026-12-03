// This file is part of fbhash
//
// Copyright (C) 2025 Erwin J. van Eijk
//
// Licensed under the EUPL, Version 1.2 or – as soon they will be approved by the European Commission - subsequent versions of the EUPL.
// You may not use this work except in compliance with the License.
// You may obtain a copy of the License at:
// https://joinup.ec.europa.eu/collection/eupl/eupl-text-eupl-12

//! Format stability (golden files) and reproducibility of the index output.
//!
//! The golden files in `tests/golden/` pin the on-disk state and database formats.
//! A deliberate format change means regenerating them (see `tests/golden/README.md`).

use assert_cmd::prelude::*;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use tempfile::tempdir;

/// Index `testdata` into `dir` and return the paths of the state and database files.
fn index_testdata(
    dir: &Path,
    binary: bool,
) -> Result<(PathBuf, PathBuf), Box<dyn std::error::Error>> {
    let extension = if binary { "bin" } else { "json" };
    let state_file = dir.join(format!("state.{extension}"));
    let database_file = dir.join(format!("database.{extension}"));

    let mut command = Command::cargo_bin("fbhash")?;
    if binary {
        command.arg("--binary");
    }
    command
        .arg("--quiet")
        .arg("index")
        .arg("--state")
        .arg(&state_file)
        .arg("--database")
        .arg(&database_file)
        .arg("testdata");
    command.assert().success();
    Ok((state_file, database_file))
}

fn assert_index_is_deterministic(binary: bool) -> Result<(), Box<dyn std::error::Error>> {
    let first_dir = tempdir()?;
    let second_dir = tempdir()?;

    let (first_state, first_database) = index_testdata(first_dir.path(), binary)?;
    let (second_state, second_database) = index_testdata(second_dir.path(), binary)?;

    assert_eq!(fs::read(first_state)?, fs::read(second_state)?);
    assert_eq!(fs::read(first_database)?, fs::read(second_database)?);
    Ok(())
}

#[test]
fn test_index_twice_gives_identical_json_output() -> Result<(), Box<dyn std::error::Error>> {
    assert_index_is_deterministic(false)
}

#[test]
fn test_index_twice_gives_identical_binary_output() -> Result<(), Box<dyn std::error::Error>> {
    assert_index_is_deterministic(true)
}

// The stored file names use the platform path separator, so the golden files only match on
// platforms that use `/`.
#[cfg(not(target_os = "windows"))]
fn assert_matches_golden(binary: bool) -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempdir()?;
    let (state_file, database_file) = index_testdata(dir.path(), binary)?;
    let golden_dir = Path::new("tests/golden");

    for produced in [state_file, database_file] {
        let file_name = produced.file_name().expect("output path has a file name");
        let golden = golden_dir.join(file_name);
        assert!(
            fs::read(&produced)?
                == fs::read(&golden).map_err(|error| {
                    format!("cannot read golden file {}: {error}", golden.display())
                })?,
            "{} differs from {}: the on-disk format changed",
            produced.display(),
            golden.display()
        );
    }
    Ok(())
}

#[test]
#[cfg(not(target_os = "windows"))]
fn test_json_output_matches_golden_files() -> Result<(), Box<dyn std::error::Error>> {
    assert_matches_golden(false)
}

#[test]
#[cfg(not(target_os = "windows"))]
fn test_binary_output_matches_golden_files() -> Result<(), Box<dyn std::error::Error>> {
    assert_matches_golden(true)
}
