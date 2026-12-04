// This file is part of fbhash
//
// Copyright (C) 2026 Erwin J. van Eijk
//
// Licensed under the EUPL, Version 1.2 or – as soon they will be approved by the European Commission - subsequent versions of the EUPL.
// You may not use this work except in compliance with the License.
// You may obtain a copy of the License at:
// https://joinup.ec.europa.eu/collection/eupl/eupl-text-eupl-12

//! Index and query through the library API, without spawning the binary.

use fbhash::fbhash::index::index_paths;
use fbhash::fbhash::query::open_state_and_database;
use fbhash::fbhash::similarities::ranked_search;
use fbhash::fbhash::utils::{Configuration, OutputFormat};
use indicatif::ProgressBar;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use tempfile::{tempdir, TempDir};

/// The name `fbhash` stores for `testdata/<name>` when indexing `testdata`.
fn stored_name(name: &str) -> String {
    Path::new("testdata")
        .join(name)
        .to_string_lossy()
        .into_owned()
}

/// Index `testdata` into a new temp directory; returns it with the state and database
/// paths.
fn index_testdata(format: OutputFormat) -> std::io::Result<(TempDir, PathBuf, PathBuf)> {
    let dir = tempdir()?;
    let state = dir.path().join("state");
    let database = dir.path().join("database");
    let testdata = PathBuf::from("testdata");
    index_paths(
        &[&testdata],
        &state,
        &database,
        &Configuration::new(format, true),
    )?;
    Ok((dir, state, database))
}

fn assert_testdata_ranking(format: OutputFormat) -> std::io::Result<()> {
    let (_dir, state, database) = index_testdata(format)?;
    let config = Configuration::new(format, true);

    let (collection, documents) = open_state_and_database(&state, &database, &config)?;
    let query = collection.compute_digest(stored_name("testfile-yes.bin"))?;
    let results = ranked_search(&query, &documents, 3, &ProgressBar::hidden());

    assert_eq!(collection.number_of_files(), 3);
    assert_eq!(documents.len(), 3);
    assert_eq!(results.len(), 3);
    assert_eq!(results[0].1.file, stored_name("testfile-yes.bin"));
    assert!(
        (results[0].0 - 1.0).abs() < 1e-9,
        "self-similarity {}",
        results[0].0
    );
    assert!(results[1..].iter().all(|(score, _)| *score == 0.0));
    Ok(())
}

#[test]
fn test_json_index_ranks_the_file_itself_first() -> std::io::Result<()> {
    assert_testdata_ranking(OutputFormat::Json)
}

#[test]
fn test_binary_index_ranks_the_file_itself_first() -> std::io::Result<()> {
    assert_testdata_ranking(OutputFormat::Binary)
}

#[test]
fn test_ranked_search_returns_at_most_k_results() -> std::io::Result<()> {
    let (_dir, state, database) = index_testdata(OutputFormat::Json)?;
    let config = Configuration::new(OutputFormat::Json, true);
    let (collection, documents) = open_state_and_database(&state, &database, &config)?;
    let query = collection.compute_digest(stored_name("testfile-yes.bin"))?;

    let results = ranked_search(&query, &documents, 1, &ProgressBar::hidden());

    assert_eq!(results.len(), 1);
    assert_eq!(results[0].1.file, stored_name("testfile-yes.bin"));
    Ok(())
}

#[test]
fn test_reading_binary_files_as_json_is_invalid_data() -> std::io::Result<()> {
    let (_dir, state, database) = index_testdata(OutputFormat::Binary)?;
    let config = Configuration::new(OutputFormat::Json, true);

    let error = open_state_and_database(&state, &database, &config)
        .expect_err("binary state must not parse as JSON");

    assert_eq!(error.kind(), ErrorKind::InvalidData);
    Ok(())
}

#[test]
fn test_reading_json_files_as_binary_is_invalid_data() -> std::io::Result<()> {
    let (_dir, state, database) = index_testdata(OutputFormat::Json)?;
    let config = Configuration::new(OutputFormat::Binary, true);

    let error = open_state_and_database(&state, &database, &config)
        .expect_err("JSON state must not decode as binary");

    assert_eq!(error.kind(), ErrorKind::InvalidData);
    Ok(())
}

#[test]
fn test_state_and_database_from_different_indexes_are_rejected() -> std::io::Result<()> {
    let (first_dir, _first_state, first_database) = index_testdata(OutputFormat::Binary)?;
    let second_dir = tempdir()?;
    let second_state = second_dir.path().join("state");
    let second_database = second_dir.path().join("database");
    let config = Configuration::new(OutputFormat::Binary, true);
    // Index a different corpus: the first index's own output directory.
    index_paths(
        &[&first_dir.path().to_path_buf()],
        &second_state,
        &second_database,
        &config,
    )?;

    let error = open_state_and_database(&second_state, &first_database, &config)
        .expect_err("mismatched state and database must be rejected");

    assert_eq!(error.kind(), ErrorKind::InvalidInput);
    assert!(
        error.to_string().contains("are not consistent"),
        "{}",
        error
    );
    Ok(())
}

#[test]
fn test_malformed_json_database_line_is_invalid_data() -> std::io::Result<()> {
    let (_dir, state, database) = index_testdata(OutputFormat::Json)?;
    let mut contents = std::fs::read_to_string(&database)?;
    contents.push_str("this is not json\n");
    std::fs::write(&database, contents)?;
    let config = Configuration::new(OutputFormat::Json, true);

    let error = open_state_and_database(&state, &database, &config)
        .expect_err("a malformed database line must be an error");

    assert_eq!(error.kind(), ErrorKind::InvalidData);
    assert!(error.to_string().contains("database line 4"), "{}", error);
    Ok(())
}

#[test]
fn test_truncated_binary_database_is_invalid_data() -> std::io::Result<()> {
    let (_dir, state, database) = index_testdata(OutputFormat::Binary)?;
    let contents = std::fs::read(&database)?;
    std::fs::write(&database, &contents[..contents.len() / 2])?;
    let config = Configuration::new(OutputFormat::Binary, true);

    let error = open_state_and_database(&state, &database, &config)
        .expect_err("a truncated database must be an error");

    assert_eq!(error.kind(), ErrorKind::InvalidData);
    Ok(())
}

#[test]
#[cfg(unix)]
fn test_unreadable_subdirectory_is_an_error_naming_it() -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempdir()?;
    let corpus = dir.path().join("corpus");
    let locked = corpus.join("locked");
    std::fs::create_dir_all(&locked)?;
    std::fs::write(corpus.join("readable.bin"), b"some readable content")?;
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000))?;
    if std::fs::read_dir(&locked).is_ok() {
        // Running as root: permissions are not enforced, so there is nothing to test.
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755))?;
        return Ok(());
    }

    let result = index_paths(
        &[&corpus],
        &dir.path().join("state"),
        &dir.path().join("database"),
        &Configuration::new(OutputFormat::Json, true),
    );
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755))?;

    let error = result.expect_err("an unreadable subdirectory must be an error");
    assert_eq!(error.kind(), ErrorKind::PermissionDenied);
    assert!(error.to_string().contains("locked"), "{}", error);
    Ok(())
}

/// Create `dir/name` holding one file per entry of `files`.
fn corpus(dir: &Path, name: &str, files: &[&str]) -> std::io::Result<PathBuf> {
    let corpus = dir.join(name);
    std::fs::create_dir(&corpus)?;
    for file in files {
        std::fs::write(corpus.join(file), format!("the contents of {}", file))?;
    }
    Ok(corpus)
}

/// The file names (without directories) recorded in an index's state and database.
fn indexed_names(state: &Path, database: &Path) -> std::io::Result<(Vec<String>, Vec<String>)> {
    let config = Configuration::new(OutputFormat::Json, true);
    let (collection, documents) = open_state_and_database(state, database, &config)?;
    let name = |path: &str| {
        Path::new(path)
            .file_name()
            .expect("an indexed path has a file name")
            .to_string_lossy()
            .into_owned()
    };
    let mut state_names: Vec<String> = collection.get_files().iter().map(|f| name(f)).collect();
    let mut database_names: Vec<String> = documents.iter().map(|d| name(&d.file)).collect();
    state_names.sort();
    database_names.sort();
    Ok((state_names, database_names))
}

#[test]
fn test_reindexing_into_the_same_files_replaces_the_index() -> std::io::Result<()> {
    let dir = tempdir()?;
    let first = corpus(dir.path(), "first", &["a.txt", "b.txt"])?;
    let second = corpus(dir.path(), "second", &["c.txt"])?;
    let state = dir.path().join("state.json");
    let database = dir.path().join("database.json");
    let config = Configuration::new(OutputFormat::Json, true);

    index_paths(&[&first], &state, &database, &config)?;
    index_paths(&[&second], &state, &database, &config)?;

    let expected = vec![String::from("c.txt")];
    assert_eq!(
        indexed_names(&state, &database)?,
        (expected.clone(), expected)
    );
    Ok(())
}

#[test]
fn test_indexing_several_paths_at_once_includes_all_files() -> std::io::Result<()> {
    let dir = tempdir()?;
    let first = corpus(dir.path(), "first", &["a.txt", "b.txt"])?;
    let second = corpus(dir.path(), "second", &["c.txt"])?;
    let state = dir.path().join("state.json");
    let database = dir.path().join("database.json");

    index_paths(
        &[&first, &second],
        &state,
        &database,
        &Configuration::new(OutputFormat::Json, true),
    )?;

    let expected: Vec<String> = ["a.txt", "b.txt", "c.txt"]
        .iter()
        .map(|n| n.to_string())
        .collect();
    assert_eq!(
        indexed_names(&state, &database)?,
        (expected.clone(), expected)
    );
    Ok(())
}

/// `length` deterministic pseudo-random bytes for `seed` (xorshift64), so test files
/// differ from each other without a random-number dependency.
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

#[test]
fn test_many_nested_files_are_indexed_completely_and_reproducibly() -> std::io::Result<()> {
    let dir = tempdir()?;
    let tree = dir.path().join("tree");
    for index in 0..100_u64 {
        let folder = tree
            .join(format!("level-{}", index % 4))
            .join(format!("sub-{}", index % 3));
        std::fs::create_dir_all(&folder)?;
        let file = folder.join(format!("file-{:03}.bin", index));
        std::fs::write(file, pseudo_random_bytes(index, 256))?;
    }
    let config = Configuration::new(OutputFormat::Json, true);

    // Index several times: a race in the parallel indexing would show up as a
    // difference between runs.
    let mut outputs = Vec::new();
    for run in 0..3 {
        let state = dir.path().join(format!("state-{}.json", run));
        let database = dir.path().join(format!("database-{}.json", run));
        index_paths(&[&tree], &state, &database, &config)?;
        outputs.push((std::fs::read(&state)?, std::fs::read(&database)?));
    }
    for (run, output) in outputs.iter().enumerate().skip(1) {
        assert!(*output == outputs[0], "run {} differs from run 0", run);
    }

    let (collection, documents) = open_state_and_database(
        &dir.path().join("state-0.json"),
        &dir.path().join("database-0.json"),
        &config,
    )?;
    assert_eq!(collection.number_of_files(), 100);
    assert_eq!(documents.len(), 100);
    for document in &documents {
        let query = collection.compute_digest(&document.file)?;
        let best = ranked_search(&query, &documents, 1, &ProgressBar::hidden());
        assert_eq!(best[0].1.file, document.file);
        assert!(
            (best[0].0 - 1.0).abs() < 1e-9,
            "{}: {}",
            document.file,
            best[0].0
        );
    }
    Ok(())
}

#[test]
fn test_indexing_a_file_path_directly_indexes_only_that_file() -> std::io::Result<()> {
    let dir = tempdir()?;
    let folder = corpus(dir.path(), "folder", &["only.txt", "other.txt"])?;
    let state = dir.path().join("state.json");
    let database = dir.path().join("database.json");

    index_paths(
        &[&folder.join("only.txt")],
        &state,
        &database,
        &Configuration::new(OutputFormat::Json, true),
    )?;

    let expected = vec![String::from("only.txt")];
    assert_eq!(
        indexed_names(&state, &database)?,
        (expected.clone(), expected)
    );
    Ok(())
}

#[test]
#[cfg(unix)]
fn test_file_symlinks_are_indexed_and_directory_symlinks_are_not_followed() -> std::io::Result<()> {
    use std::os::unix::fs::symlink;

    let dir = tempdir()?;
    let target = corpus(dir.path(), "target", &["real.txt"])?;
    let linked_directory = corpus(dir.path(), "linked-directory", &["hidden.txt"])?;
    let tree = corpus(dir.path(), "tree", &["plain.txt"])?;
    symlink(target.join("real.txt"), tree.join("file-link.txt"))?;
    symlink(&linked_directory, tree.join("directory-link"))?;
    let state = dir.path().join("state.json");
    let database = dir.path().join("database.json");

    index_paths(
        &[&tree],
        &state,
        &database,
        &Configuration::new(OutputFormat::Json, true),
    )?;

    // The file link is stored under its own path; nothing behind the directory link.
    let expected = vec![String::from("file-link.txt"), String::from("plain.txt")];
    assert_eq!(
        indexed_names(&state, &database)?,
        (expected.clone(), expected)
    );
    Ok(())
}
