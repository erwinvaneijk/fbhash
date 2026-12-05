// This file is part of fbhash
//
// Copyright (C) 2025 Erwin J. van Eijk
//
// Licensed under the EUPL, Version 1.2 or – as soon they will be approved by the European Commission - subsequent versions of the EUPL.
// You may not use this work except in compliance with the License.
// You may obtain a copy of the License at:
// https://joinup.ec.europa.eu/collection/eupl/eupl-text-eupl-12

use console::style;
use std::fs::File;
use std::io;
use std::io::prelude::*;
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use rayon::prelude::*;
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

// Pending chunks are merged into the collection once they reach a quarter of its size (plus
// this floor), so merging stays cheap per document and the batch stays small next to it.
const MIN_MERGE_BATCH: usize = 1 << 22;

#[derive(Default)]
struct PassOneState {
    collection: DocumentCollection,
    pending_chunks: Vec<u64>,
    pending_names: Vec<String>,
}

impl PassOneState {
    fn merge_pending(&mut self) {
        self.collection
            .add_documents(&mut self.pending_chunks, &self.pending_names);
        self.pending_names.clear();
    }
}

// Count, for each chunk, how many of `files` contain it. Returns the collection and the
// files that could be read, in the order of `files`; the others are skipped with a warning.
fn count_document_frequencies<'a>(
    files: &'a [PathBuf],
    config: &Configuration,
) -> (DocumentCollection, Vec<&'a PathBuf>) {
    let progress_bar = create_progress_bar(files.len() as u64, config);
    let state = Mutex::new(PassOneState::default());
    let indexed_files: Vec<&PathBuf> = files
        .par_iter()
        .filter(|file_path| {
            let frequencies = File::open(file_path).map(file_frequencies);
            progress_bar.inc(1);
            match frequencies {
                Ok(frequencies) => {
                    let mut state = state
                        .lock()
                        .expect("no thread panics while holding the collection");
                    state.pending_chunks.extend(frequencies.keys());
                    state
                        .pending_names
                        .push(file_path.to_string_lossy().into_owned());
                    if state.pending_chunks.len()
                        >= state.collection.number_of_chunks() / 4 + MIN_MERGE_BATCH
                    {
                        state.merge_pending();
                    }
                    true
                }
                Err(error) => {
                    // Skip the file but say so: a silently incomplete index misleads.
                    progress_bar.suspend(|| {
                        eprintln!("Warning: skipping {}: {}", file_path.display(), error)
                    });
                    false
                }
            }
        })
        .collect();
    progress_bar.finish_and_clear();
    let mut state = state
        .into_inner()
        .expect("no thread panics while holding the collection");
    state.merge_pending();
    (state.collection, indexed_files)
}

fn compute_indexed_document(
    file_path: &Path,
    collection: &DocumentCollection,
) -> io::Result<Document> {
    let digest = collection.compute_digest(file_path).map_err(|error| {
        io::Error::new(
            error.kind(),
            format!("{} changed during indexing: {}", file_path.display(), error),
        )
    })?;
    Ok(Document {
        file: file_path.to_string_lossy().into_owned(),
        chunks: Vec::new(),
        digest,
    })
}

// Re-read each file, compute its digest against `collection` and write it out, holding only
// one batch of documents in memory at a time.
fn write_database(
    files: &[&PathBuf],
    collection: &DocumentCollection,
    results_file: &PathBuf,
    config: &Configuration,
) -> io::Result<()> {
    let mut output = BufWriter::new(File::create(results_file)?);
    if let OutputFormat::Binary = config.output_format {
        // postcard encodes a sequence as its length followed by the elements, so the
        // documents can be written one by one and still read back as a `Vec<Document>`.
        postcard::to_io(&files.len(), &mut output).map_err(io::Error::other)?;
    }
    let progress_bar = create_progress_bar(files.len() as u64, config);
    for batch in files.chunks(rayon::current_num_threads()) {
        let documents: Vec<Document> = batch
            .par_iter()
            .map(|file_path| compute_indexed_document(file_path, collection))
            .collect::<io::Result<_>>()?;
        for document in &documents {
            match config.output_format {
                OutputFormat::Binary => {
                    postcard::to_io(document, &mut output).map_err(io::Error::other)?;
                }
                OutputFormat::Json => {
                    serde_json::to_writer(&mut output, document)?;
                    output.write_all(b"\n")?;
                }
            }
        }
        progress_bar.inc(documents.len() as u64);
    }
    progress_bar.finish_and_clear();
    output.flush()
}

/// Index every file under `paths` (symlinks to directories are not followed), and
/// write the collection state to `output_state_file` and the document digests to
/// `results_file`, in `config.output_format`. Unreadable files are skipped with a warning.
///
/// Every file is read twice: once to count chunks over the collection, once to compute its
/// digest. Neither pass keeps a file's contents or its chunks in memory.
pub fn index_paths(
    paths: &[&PathBuf],
    output_state_file: &PathBuf,
    results_file: &PathBuf,
    config: &Configuration,
) -> io::Result<()> {
    if !config.quiet {
        println!(
            "{} Processing paths to process...",
            style("[1/4]").bold().dim()
        );
    }

    let mut files: Vec<PathBuf> = Vec::new();
    for path in paths.iter() {
        files.extend(get_files_from_dir(path)?);
    }

    if !config.quiet {
        println!(
            "{} Updating the internal dictionary...",
            style("[2/4]").bold().dim()
        );
    }

    let (document_collection, indexed_files) = count_document_frequencies(&files, config);

    if !config.quiet {
        println!(
            "{} Output the frequencies state...",
            style("[3/4]").bold().dim()
        );
    }

    // Buffered: the serializers issue many small writes. Flushed explicitly to see errors.
    let mut state_output = BufWriter::new(File::create(output_state_file)?);
    match config.output_format {
        OutputFormat::Json => {
            serde_json::to_writer_pretty(&mut state_output, &document_collection)?
        }
        OutputFormat::Binary => {
            postcard::to_io(&document_collection, &mut state_output).map_err(io::Error::other)?;
        }
    }
    state_output.flush()?;

    if !config.quiet {
        println!(
            "{} Updating statistics and writing the file database to {}",
            style("[4/4]").bold().dim(),
            results_file.display()
        );
    }

    write_database(&indexed_files, &document_collection, results_file, config)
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
