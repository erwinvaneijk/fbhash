// This file is part of fbhash
//
// Copyright (C) 2025 Erwin J. van Eijk
//
// Licensed under the EUPL, Version 1.2 or – as soon they will be approved by the European Commission - subsequent versions of the EUPL.
// You may not use this work except in compliance with the License.
// You may obtain a copy of the License at:
// https://joinup.ec.europa.eu/collection/eupl/eupl-text-eupl-12

use assert_cmd::prelude::*;
use std::process::Command;
use tempfile::tempdir;

#[test]
fn test_testdata_integration() -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempdir()?;
    let output_state_file = dir.path().join("output_state_file.json");
    let database_file = dir.path().join("database.json");
    let paths = ["testdata"];
    let files = ["testdata/testfile-yes.bin"];
    let number_of_results = 5;

    let mut index_command = Command::cargo_bin("fbhash")?;
    index_command
        .arg("index")
        .arg("--state")
        .arg(output_state_file.clone())
        .arg("--database")
        .arg(database_file.to_str().unwrap())
        .arg(paths[0]);
    index_command.assert().success();

    let mut query_command = Command::cargo_bin("fbhash")?;
    query_command
        .arg("query")
        .arg(format!("-n={}", number_of_results))
        .arg("--database")
        .arg(database_file.clone())
        .arg("--state")
        .arg(output_state_file.clone())
        .arg(files[0]);

    #[cfg(not(target_os = "windows"))]
    query_command.assert().success().stdout(format!(
        "Similarities for {}\n\
Results: 3\n\
testdata/testfile-yes.bin => (0.9999999999999999) testdata/testfile-yes.bin\n\
testdata/testfile-yes.bin => (0) testdata/testfile-zero.bin\n\
testdata/testfile-yes.bin => (0) testdata/testfile-zero-length\n\n",
        files[0]
    ));

    #[cfg(target_os = "windows")]
    query_command.assert().success().stdout(format!(
        "Similarities for {}\n\
Results: 3\n\
testdata/testfile-yes.bin => (0.9999999999999999) testdata\\testfile-yes.bin\n\
testdata/testfile-yes.bin => (0) testdata\\testfile-zero.bin\n\
testdata/testfile-yes.bin => (0) testdata\\testfile-zero-length\n\n",
        files[0]
    ));

    dir.close()?;
    Ok(())
}

#[test]
fn test_quiet_integration() -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempdir()?;
    let output_state_file = dir.path().join("output_state_file.json");
    let database_file = dir.path().join("database.json");
    let paths = ["testdata"];
    let files = ["testdata/testfile-yes.bin"];
    let number_of_results = 5;

    let mut index_command = Command::cargo_bin("fbhash")?;
    index_command
        .arg("--quiet")
        .arg("index")
        .arg("--state")
        .arg(output_state_file.clone())
        .arg("--database")
        .arg(database_file.to_str().unwrap())
        .arg(paths[0]);
    index_command.assert().success().stdout("");

    let mut query_command = Command::cargo_bin("fbhash")?;
    query_command
        .arg("--quiet")
        .arg("query")
        .arg(format!("-n={}", number_of_results))
        .arg("--database")
        .arg(database_file.clone())
        .arg("--state")
        .arg(output_state_file.clone())
        .arg(files[0]);

    #[cfg(not(target_os = "windows"))]
    query_command.assert().success().stdout(format!(
        "Similarities for {}\n\
Results: 3\n\
testdata/testfile-yes.bin => (0.9999999999999999) testdata/testfile-yes.bin\n\
testdata/testfile-yes.bin => (0) testdata/testfile-zero.bin\n\
testdata/testfile-yes.bin => (0) testdata/testfile-zero-length\n\n",
        files[0]
    ));

    #[cfg(target_os = "windows")]
    query_command.assert().success().stdout(format!(
        "Similarities for {}\n\
Results: 3\n\
testdata/testfile-yes.bin => (0.9999999999999999) testdata\\testfile-yes.bin\n\
testdata/testfile-yes.bin => (0) testdata\\testfile-zero.bin\n\
testdata/testfile-yes.bin => (0) testdata\\testfile-zero-length\n\n",
        files[0]
    ));

    dir.close()?;
    Ok(())
}

#[test]
fn test_testdata_format_wrong() -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempdir()?;
    let output_state_file = dir.path().join("output_state_file.bin");
    let database_file = dir.path().join("database.bin");
    let paths = ["testdata"];
    let files = ["testdata/testfile-yes.bin"];
    let number_of_results = 5;

    let mut index_command = Command::cargo_bin("fbhash")?;
    index_command
        .arg("--binary")
        .arg("index")
        .arg("--state")
        .arg(output_state_file.clone())
        .arg("--database")
        .arg(database_file.to_str().unwrap())
        .arg(paths[0]);
    index_command.assert().success();

    let mut query_command = Command::cargo_bin("fbhash")?;
    query_command
        .arg("query")
        .arg(format!("-n={}", number_of_results))
        .arg("--database")
        .arg(database_file.clone())
        .arg("--state")
        .arg(output_state_file.clone())
        .arg(files[0]);

    #[cfg(not(target_os = "windows"))]
    query_command.assert().failure().stderr("Error: Custom { kind: InvalidData, error: Error(\"expected value\", line: 1, column: 1) }\n");

    #[cfg(target_os = "windows")]
    query_command.assert().failure().stderr("Error: Custom { kind: InvalidData, error: Error(\"expected value\", line: 1, column: 1) }\n");

    dir.close()?;
    Ok(())
}

#[test]
fn test_query_for_missing_file_fails_without_panicking() -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempdir()?;
    let state_file = dir.path().join("state.json");
    let database_file = dir.path().join("database.json");
    let missing_file = dir.path().join("does-not-exist.bin");
    Command::cargo_bin("fbhash")?
        .arg("--quiet")
        .arg("index")
        .arg("--state")
        .arg(&state_file)
        .arg("--database")
        .arg(&database_file)
        .arg("testdata")
        .assert()
        .success();

    let output = Command::cargo_bin("fbhash")?
        .arg("--quiet")
        .arg("query")
        .arg("--state")
        .arg(&state_file)
        .arg("--database")
        .arg(&database_file)
        .arg(&missing_file)
        .output()?;

    let stderr = String::from_utf8(output.stderr)?;
    assert!(!output.status.success());
    assert!(stderr.starts_with("Error: "), "{}", stderr);
    assert!(stderr.contains("kind: NotFound"), "{}", stderr);
    assert!(stderr.contains("does-not-exist.bin"), "{}", stderr);
    assert!(!stderr.contains("panicked"), "{}", stderr);
    Ok(())
}
