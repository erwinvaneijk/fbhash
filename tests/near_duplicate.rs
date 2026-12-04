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
const FILLER_DOCUMENTS: usize = 20;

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

/// Write the documents into `corpus`: an original, a 5% edit of it, an unrelated text of
/// the same length, and filler documents.
fn write_corpus(corpus: &Path) -> std::io::Result<()> {
    let original = &include_bytes!("../README.md")[..TEXT_LENGTH];
    let unrelated = &include_bytes!("../LICENSE")[..TEXT_LENGTH];
    fs::write(corpus.join(ORIGINAL), original)?;
    fs::write(corpus.join(EDITED), edit_five_percent(original))?;
    fs::write(corpus.join(OTHER), unrelated)?;
    // FbHash weights a chunk by log10(N / df): in a 3-document index a chunk only the edited
    // copy has outweighs a shared one almost 3 to 1, so the edits dominate the score. Filler
    // documents sharing nothing with the texts make N realistic without changing any df.
    for index in 0..FILLER_DOCUMENTS {
        fs::write(
            corpus.join(format!("filler-{:02}.bin", index)),
            pseudo_random_bytes(index as u64, TEXT_LENGTH),
        )?;
    }
    Ok(())
}

/// `length` deterministic pseudo-random bytes for `seed` (xorshift64).
fn pseudo_random_bytes(seed: u64, length: usize) -> Vec<u8> {
    let mut state = seed.wrapping_mul(6364136223846793005) | 1;
    (0..length)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state >> 24) as u8
        })
        .collect()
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
            "-n=100".as_ref(),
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

        assert_eq!(
            ranking[0].0, counterpart,
            "ranking for {}: {:?}",
            query, ranking
        );
        let other_score = ranking
            .iter()
            .find(|(name, _)| name == OTHER)
            .map(|(_, score)| *score)
            .expect("the unrelated text is ranked");
        assert!(
            ranking[0].1 > 0.9,
            "{} -> {} scored {}",
            query,
            counterpart,
            ranking[0].1
        );
        assert!(
            other_score < 0.2,
            "{} -> {} scored {}",
            query,
            OTHER,
            other_score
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
