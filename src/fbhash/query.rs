// This file is part of fbhash
//
// Copyright (C) 2025 Erwin J. van Eijk
//
// Licensed under the EUPL, Version 1.2 or – as soon they will be approved by the European Commission - subsequent versions of the EUPL.
// You may not use this work except in compliance with the License.
// You may obtain a copy of the License at:
// https://joinup.ec.europa.eu/collection/eupl/eupl-text-eupl-12

use bincode::error::DecodeError;
use hashbrown::HashSet;
use serde::de::DeserializeOwned;
use std::cmp::Ordering;
use std::fs::File;
use std::io::BufRead;
use std::io::BufReader;
use std::io::Read;
use std::path::{Path, PathBuf};

use crate::fbhash::similarities::*;
use crate::fbhash::utils::*;

fn read_database_in_json<R: BufRead>(
    file: &mut R,
    expected_files: usize,
    config: &Configuration,
) -> Result<Vec<Document>, std::io::Error> {
    let progress_bar = create_progress_bar(expected_files as u64, config);
    let mut documents: Vec<Document> = Vec::new();
    for (line_number, line) in file.lines().enumerate() {
        let doc: Document = serde_json::from_str(&line?).map_err(|error| {
            std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("database line {}: {}", line_number + 1, error),
            )
        })?;
        progress_bar.inc(1);
        progress_bar.set_message(format!("{:?}", doc.file.as_str()));
        documents.push(doc);
    }
    progress_bar.finish_and_clear();
    Ok(documents)
}

/// Decode bincode from `reader`, which holds `encoded_length` bytes. bincode allocates what
/// a length prefix claims before reading the data, so a corrupt file could ask for
/// gigabytes. Its limit is a compile-time constant, so pick one that covers 16 times the
/// input: more than any valid file of that size decodes to.
fn decode_binary<T: DeserializeOwned, R: Read>(
    reader: &mut R,
    encoded_length: u64,
) -> Result<T, DecodeError> {
    let config = bincode::config::standard();
    let budget = encoded_length.saturating_mul(16);
    if budget <= 1 << 20 {
        bincode::serde::decode_from_std_read(reader, config.with_limit::<{ 1 << 20 }>())
    } else if budget <= 1 << 25 {
        bincode::serde::decode_from_std_read(reader, config.with_limit::<{ 1 << 25 }>())
    } else if budget <= 1 << 30 {
        bincode::serde::decode_from_std_read(reader, config.with_limit::<{ 1 << 30 }>())
    } else {
        // shortcut: files over 64 MiB decode without a limit; T-25 replaces bincode.
        bincode::serde::decode_from_std_read(reader, config)
    }
}

fn read_database_binary<R: BufRead>(
    file: &mut R,
    expected_files: usize,
    config: &Configuration,
) -> Result<Vec<Document>, std::io::Error> {
    let progress_bar = create_progress_bar(expected_files as u64, config);
    let documents: Vec<Document> =
        decode_binary(&mut progress_bar.wrap_read(file), expected_files as u64).map_err(
            |error| std::io::Error::new(std::io::ErrorKind::InvalidData, error.to_string()),
        )?;
    progress_bar.finish_and_clear();
    Ok(documents)
}

fn verify_consistency(_document_collection: &DocumentCollection, _documents: &[Document]) -> bool {
    let document_name_set: HashSet<String> = _documents.iter().map(|d| d.file.clone()).collect();
    let all_collection_in_documents = _document_collection
        .get_files()
        .iter()
        .all(|f| document_name_set.contains(f));
    let all_documents_in_collection = _documents
        .iter()
        .all(|d| _document_collection.exists_file(&d.file));
    all_collection_in_documents && all_documents_in_collection
}

/// Open `path`, putting the path in the error message: `File::open`'s error omits it.
fn open_naming_path(path: &Path) -> std::io::Result<File> {
    File::open(path).map_err(|error| {
        std::io::Error::new(error.kind(), format!("{}: {}", path.display(), error))
    })
}

/// Read an index written by [`index_paths`](crate::fbhash::index::index_paths). Fails if
/// a file is missing or unreadable, or if the state and database list different files.
pub fn open_state_and_database(
    state_path: &Path,
    database_path: &Path,
    config: &Configuration,
) -> Result<(DocumentCollection, Vec<Document>), std::io::Error> {
    let state_file = open_naming_path(state_path)?;
    let state_length = state_file.metadata()?.len();
    let progress_bar = create_progress_bar(state_length, config);
    progress_bar.println(format!("Reading state from path: {}", state_path.display()));
    let document_collection: DocumentCollection = match config.output_format {
        OutputFormat::Json => serde_json::from_reader(&mut progress_bar.wrap_read(state_file))?,
        OutputFormat::Binary => {
            match decode_binary(&mut progress_bar.wrap_read(state_file), state_length) {
                Ok(collection) => collection,
                Err(_) => {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::InvalidData,
                        "Failed to read state file",
                    ))
                }
            }
        }
    };

    progress_bar.println(format!(
        "Reading the database with the files: {}",
        database_path.display()
    ));
    progress_bar.finish_and_clear();
    let inner_file = open_naming_path(database_path)?;
    let expected_length = inner_file.metadata()?.len();
    let mut file = BufReader::new(inner_file);
    let documents: Vec<Document> = match config.output_format {
        OutputFormat::Json => {
            read_database_in_json(&mut file, document_collection.number_of_files(), config)?
        }
        OutputFormat::Binary => read_database_binary(&mut file, expected_length as usize, config)?,
    };
    if !verify_consistency(&document_collection, &documents) {
        Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!(
                "{} and {} are not consistent",
                state_path.display(),
                database_path.display()
            ),
        ))
    } else {
        Ok((document_collection, documents))
    }
}

/// For each of `files`, print the `number_of_results` indexed files most similar to it,
/// best first, to standard output.
pub fn query_for_results(
    state_path: &Path,
    database_path: &Path,
    files: &[&PathBuf],
    number_of_results: usize,
    config: &Configuration,
) -> std::result::Result<(), std::io::Error> {
    let (document_collection, documents) =
        open_state_and_database(state_path, database_path, config)?;
    for file_name in files {
        let document = document_collection
            .compute_digest(file_name)
            .map_err(|error| {
                std::io::Error::new(error.kind(), format!("{}: {}", file_name.display(), error))
            })?;
        let progress_bar =
            create_progress_bar(document_collection.number_of_files() as u64, config);
        if !config.quiet {
            progress_bar.println("Compute the files that are most similar in the set");
        }
        let mut results = ranked_search(&document, &documents, number_of_results, &progress_bar);
        // For better testing purposes, the result is sorted by priority, file,
        // so the output can be predictable.
        results.sort_by(|a, b| {
            if a.0 < b.0 {
                Ordering::Less
            } else if a.0 > b.0 {
                Ordering::Greater
            } else {
                a.1.file.cmp(&b.1.file)
            }
        });
        // Get the best results first.
        results.reverse();
        progress_bar.finish_and_clear();
        println!("Similarities for {}", file_name.display());
        println!("Results: {}", results.len());
        for result in &results {
            println!(
                "{} => ({}) {}",
                file_name.display(),
                result.0,
                result.1.file
            );
        }
        println!();
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fbhash::index::index_paths;
    use crate::fbhash::test_fixtures::{Fixtures, YES_FILE};
    use float_cmp::approx_eq;
    use pretty_assertions::assert_eq;
    use tempfile::tempdir;

    #[test]
    fn test_deserialization_from_string() {
        let s = "{\"file\":\"example.bin\",\"chunks\":[],\"digest\":[[0, -8.252427688355256]]}";
        let doc: Document = serde_json::from_slice(s.as_bytes()).unwrap();
        assert_eq!("example.bin", doc.file);
        assert!(approx_eq!(
            f64,
            -8.252427,
            doc.digest[0].1,
            epsilon = 0.000001
        ));
    }

    #[test]
    fn test_binary_length_prefix_beyond_the_input_fails_without_allocating() {
        // One file name, whose varint length prefix (253: a u64 follows) claims 1 TiB.
        let mut state: Vec<u8> = vec![1, 253];
        state.extend_from_slice(&(1u64 << 40).to_le_bytes());

        let result: Result<DocumentCollection, DecodeError> =
            decode_binary(&mut state.as_slice(), state.len() as u64);

        assert!(matches!(result, Err(DecodeError::LimitExceeded)));
    }

    #[test]
    fn test_full_query() -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempdir()?;
        let state_path = dir.path().join("output_state_file.json");
        let config = Configuration::new(OutputFormat::Json, true);
        let database_file = dir.path().join("database.json").to_path_buf();
        let fixtures = Fixtures::new()?;
        let test_data_path = fixtures.dir().to_path_buf();
        let paths: Vec<&PathBuf> = vec![&test_data_path];
        let file_name = PathBuf::from(fixtures.path(YES_FILE));
        let files = [file_name];
        // First index everything
        index_paths(paths.as_slice(), &state_path, &database_file, &config)?;
        // Try and open the resulting file
        let (document_collection, documents) =
            open_state_and_database(&state_path, &database_file, &config)?;
        // Look up the first document
        let document = document_collection
            .compute_digest(files[0].to_str().expect("Valid filename"))
            .ok()
            .unwrap();
        let progress_bar =
            create_progress_bar(document_collection.number_of_files() as u64, &config);
        // Find the file that matches the first file most
        let results = ranked_search(
            &document,
            &documents,
            document_collection.number_of_files(),
            &progress_bar,
        );
        assert_eq!(
            results[0].1.file,
            files[0].to_str().expect("Valid filename")
        );
        // We are matching similarity now, to find the most similar file.
        assert!(approx_eq!(f64, 1.000000, results[0].0, epsilon = 0.000001));
        dir.close()?;
        Ok(())
    }
}
