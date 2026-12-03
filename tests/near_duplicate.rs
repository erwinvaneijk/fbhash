// This file is part of fbhash
//
// Copyright (C) 2026 Erwin J. van Eijk
//
// Licensed under the EUPL, Version 1.2 or – as soon they will be approved by the European Commission - subsequent versions of the EUPL.
// You may not use this work except in compliance with the License.
// You may obtain a copy of the License at:
// https://joinup.ec.europa.eu/collection/eupl/eupl-text-eupl-12

//! The product claim end to end: a lightly edited copy of a text is found as the most
//! similar document to its original, and an unrelated text ranks below it.

use assert_cmd::prelude::*;
use std::fs;
use std::path::Path;
use std::process::Command;
use tempfile::tempdir;

const TEXT_LENGTH: usize = 4096;
const ORIGINAL: &str = "orig.txt";
const EDITED: &str = "edited.txt";
const OTHER: &str = "other.txt";

/// `original` with 5% of its bytes overwritten, in word-sized runs: 25 bytes in every
/// 500-byte block.
fn edit_five_percent(original: &[u8]) -> Vec<u8> {
    let mut edited = original.to_vec();
    for block_start in (0..edited.len()).step_by(500) {
        let end = (block_start + 275).min(edited.len());
        let start = (block_start + 250).min(end);
        edited[start..end].fill(b'#');
    }
    edited
}

/// Write the three documents into `corpus`: an original, a 5% edit of it, and an
/// unrelated text of the same length.
fn write_corpus(corpus: &Path) -> std::io::Result<()> {
    let original = &include_bytes!("../README.md")[..TEXT_LENGTH];
    let unrelated = &include_bytes!("../LICENSE")[..TEXT_LENGTH];
    fs::write(corpus.join(ORIGINAL), original)?;
    fs::write(corpus.join(EDITED), edit_five_percent(original))?;
    fs::write(corpus.join(OTHER), unrelated)?;
    Ok(())
}

/// Run `fbhash` with the global flags, then the subcommand and its arguments.
fn fbhash(
    binary: bool,
    arguments: &[&std::ffi::OsStr],
) -> Result<Command, Box<dyn std::error::Error>> {
    let mut command = Command::cargo_bin("fbhash")?;
    if binary {
        command.arg("--binary");
    }
    command.arg("--quiet").args(arguments);
    Ok(command)
}

/// Query `file` and return `(file name, score)` for every other document, best first.
fn ranked_others(
    binary: bool,
    state: &Path,
    database: &Path,
    file: &Path,
) -> Result<Vec<(String, f64)>, Box<dyn std::error::Error>> {
    let output = fbhash(
        binary,
        &[
            "query".as_ref(),
            "-n=10".as_ref(),
            "--state".as_ref(),
            state.as_os_str(),
            "--database".as_ref(),
            database.as_os_str(),
            file.as_os_str(),
        ],
    )?
    .output()?;
    assert!(output.status.success(), "query failed: {:?}", output);

    let query_name = file.file_name().expect("query file has a name");
    let stdout = String::from_utf8(output.stdout)?;
    let mut ranking = Vec::new();
    for line in stdout.lines().filter(|line| line.contains(" => (")) {
        // Lines look like: "<query> => (<score>) <document>"
        let (_, result) = line.split_once(" => (").expect("result line");
        let (score, document) = result.split_once(") ").expect("score and document");
        let document_name = Path::new(document)
            .file_name()
            .expect("document has a name")
            .to_string_lossy()
            .into_owned();
        if document_name != query_name.to_string_lossy() {
            ranking.push((document_name, score.parse::<f64>()?));
        }
    }
    Ok(ranking)
}

fn assert_near_duplicates_are_found(binary: bool) -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempdir()?;
    let corpus = dir.path().join("corpus");
    fs::create_dir(&corpus)?;
    write_corpus(&corpus)?;
    let state = dir.path().join("state");
    let database = dir.path().join("database");
    fbhash(
        binary,
        &[
            "index".as_ref(),
            "--state".as_ref(),
            state.as_os_str(),
            "--database".as_ref(),
            database.as_os_str(),
            corpus.as_os_str(),
        ],
    )?
    .assert()
    .success();

    for (query, counterpart) in [(EDITED, ORIGINAL), (ORIGINAL, EDITED)] {
        let ranking = ranked_others(binary, &state, &database, &corpus.join(query))?;

        let names: Vec<&str> = ranking.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(names, [counterpart, OTHER], "ranking for {}", query);
        assert!(
            ranking[0].1 > 0.9,
            "{} -> {} scored {}",
            query,
            counterpart,
            ranking[0].1
        );
        assert!(
            ranking[1].1 < 0.2,
            "{} -> {} scored {}",
            query,
            OTHER,
            ranking[1].1
        );
    }
    Ok(())
}

#[test]
fn test_near_duplicate_ranks_first_with_json_files() -> Result<(), Box<dyn std::error::Error>> {
    assert_near_duplicates_are_found(false)
}

#[test]
fn test_near_duplicate_ranks_first_with_binary_files() -> Result<(), Box<dyn std::error::Error>> {
    assert_near_duplicates_are_found(true)
}
