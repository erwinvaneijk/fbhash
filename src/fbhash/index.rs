// This file is part of fbhash
//
// Copyright (C) 2025 Erwin J. van Eijk
//
// Licensed under the EUPL, Version 1.2 or – as soon they will be approved by the European Commission - subsequent versions of the EUPL.
// You may not use this work except in compliance with the License.
// You may obtain a copy of the License at:
// https://joinup.ec.europa.eu/collection/eupl/eupl-text-eupl-12

use console::style;
use hashbrown::HashMap;
use std::cell::RefCell;
use std::fs::File;
use std::io;
use std::io::prelude::*;
use std::io::BufWriter;
use std::sync::mpsc;
use std::sync::mpsc::{Receiver, Sender};

use indicatif::{ProgressBar, ProgressIterator};
use rayon::prelude::*;
use std::path::PathBuf;
use walkdir::WalkDir;

use crate::fbhash::similarities::*;
use crate::fbhash::utils::*;

fn get_files_from_dir(start_path: &PathBuf) -> io::Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    for entry in WalkDir::new(start_path)
        .sort_by_file_name()
        .follow_links(false)
    {
        // walkdir's message names the path; io::Error::from(walkdir::Error) would drop it.
        let entry = entry.map_err(|error| {
            let kind = error
                .io_error()
                .map_or(io::ErrorKind::Other, |io_error| io_error.kind());
            io::Error::new(kind, error.to_string())
        })?;
        if entry.path().is_file() {
            files.push(entry.into_path());
        }
    }
    Ok(files)
}

// Write the results to a binary file.
fn write_database_state_binary(results: &[Document], results_file: &PathBuf) -> io::Result<()> {
    let mut output = BufWriter::new(File::create(results_file)?);
    let config: bincode::config::Configuration = bincode::config::standard();
    bincode::serde::encode_into_std_write(results, &mut output, config)
        .map_err(io::Error::other)?;
    output.flush()
}

fn write_database_state(
    updated_results: &[Document],
    results_file: &PathBuf,
    config: &Configuration,
) -> io::Result<()> {
    match config.output_format {
        OutputFormat::Binary => write_database_state_binary(updated_results, results_file),
        OutputFormat::Json => {
            let final_progress = create_progress_bar(updated_results.len() as u64, config);
            let mut output = BufWriter::new(File::create(results_file)?);
            updated_results
                .iter()
                .progress_with(final_progress)
                .try_for_each(|doc| {
                    serde_json::to_writer(&mut output, doc)?;
                    output.write_all(b"\n")
                })?;
            output.flush()
        }
    }
}

fn index_directory(
    start_path: &PathBuf,
    document_collection: &RefCell<DocumentCollection>,
    config: &Configuration,
) -> io::Result<Vec<Document>> {
    let files: Vec<PathBuf> = get_files_from_dir(start_path)?;
    let number_of_files = files.len() as u64;

    let pb = create_progress_bar(number_of_files, config);
    type HashSender = Sender<(HashMap<u64, usize>, String)>;
    type HashReceiver = Receiver<(HashMap<u64, usize>, String)>;
    let (sender, receiver): (HashSender, HashReceiver) = mpsc::channel();
    let results: Vec<Document> = files
        .par_iter()
        .map_with(sender, |s, file_path| {
            match compute_document(&file_path.to_string_lossy()) {
                Ok((document, file_frequencies)) => {
                    pb.inc(1);
                    s.send((file_frequencies, document.file.clone()))
                        .expect("the receiver lives until indexing is done");
                    Some(document)
                }
                Err(error) => {
                    // Skip the file but say so: a silently incomplete index misleads.
                    pb.suspend(|| {
                        eprintln!("Warning: skipping {}: {}", file_path.display(), error)
                    });
                    None
                }
            }
        })
        .fold(Vec::new, |mut left, right: Option<Document>| {
            if let Some(value) = right {
                left.push(value);
            }
            left
        })
        .reduce(Vec::new, |mut left, right| {
            left.extend(right);
            left
        });
    pb.finish_and_clear();

    if !config.quiet {
        println!(
            "{} Updating the internal dictionary...",
            style("[2/5]").bold().dim()
        );
    }

    let new_pb = create_progress_bar(number_of_files, config);
    let mut dc = document_collection.borrow_mut();
    receiver
        .iter()
        .progress_with(new_pb)
        .for_each(|(hash, name)| {
            dc.update_collection(&hash, &[name]);
        });
    pb.finish_and_clear();
    Ok(results)
}

/// Index every file under `paths` (symlinks to directories are not followed), and
/// write the collection state to `output_state_file` and the document digests to
/// `results_file`, in `config.output_format`. Unreadable files are skipped with a warning.
pub fn index_paths(
    paths: &[&PathBuf],
    output_state_file: &PathBuf,
    results_file: &PathBuf,
    config: &Configuration,
) -> io::Result<()> {
    let document_collection = RefCell::new(DocumentCollection::new());

    if !config.quiet {
        println!(
            "{} Processing paths to process...",
            style("[1/5]").bold().dim()
        );
    }

    let mut results: Vec<_> = Vec::new();
    for path in paths.iter() {
        let mut intermediate_results = index_directory(path, &document_collection, config)?;
        results.append(&mut intermediate_results);
    }

    if !config.quiet {
        println!(
            "{} Output the frequencies state...",
            style("[3/5]").bold().dim()
        );
    }

    // Buffered: the serializers issue many small writes. Flushed explicitly to see errors.
    let mut state_output = BufWriter::new(File::create(output_state_file)?);
    let doc_ref: &DocumentCollection = &(document_collection.borrow());
    match config.output_format {
        OutputFormat::Json => serde_json::to_writer_pretty(&mut state_output, doc_ref)?,
        OutputFormat::Binary => {
            let config: bincode::config::Configuration = bincode::config::standard();
            bincode::serde::encode_into_std_write(doc_ref, &mut state_output, config)
                .map_err(io::Error::other)?;
        }
    }
    state_output.flush()?;

    if !config.quiet {
        println!("{} Updating statistics...", style("[4/5]").bold().dim());
    }

    let progress_bar: ProgressBar = create_progress_bar(results.len() as u64, config);
    let the_collection = document_collection.borrow().copy();
    let updated_results: Vec<Document> = results
        .into_par_iter()
        .map(|doc| {
            progress_bar.inc(1);
            Document {
                file: doc.file.to_string(),
                chunks: Vec::new(), // Remove the old chunks, we don't need them anymore
                digest: the_collection.compute_document_digest(&doc.chunks),
            }
        })
        .collect();
    progress_bar.finish_and_clear();

    if !config.quiet {
        println!(
            "{} Output file database to {}",
            console::style("[5/5]").bold().dim(),
            results_file.display()
        );
    }

    let res = write_database_state(&updated_results, results_file, config);
    progress_bar.finish_and_clear();
    res
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fbhash::test_fixtures::{Fixtures, EMPTY_FILE, YES_FILE, ZERO_FILE};
    use pretty_assertions::assert_eq;
    use std::fs;

    #[test]
    fn test_get_files_from_dir_returns_only_files_depth_first_by_name() -> io::Result<()> {
        let fixtures = Fixtures::new()?;
        let nested = fixtures.dir().join("nested");
        fs::create_dir(&nested)?;
        fs::write(nested.join("inner.bin"), b"inner")?;

        let result = get_files_from_dir(&fixtures.dir().to_path_buf())?;

        assert_eq!(
            result,
            vec![
                nested.join("inner.bin"),
                fixtures.dir().join(YES_FILE),
                fixtures.dir().join(EMPTY_FILE),
                fixtures.dir().join(ZERO_FILE),
            ]
        );
        Ok(())
    }
}
