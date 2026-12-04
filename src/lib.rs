// This file is part of fbhash
//
// Copyright (C) 2026 Erwin J. van Eijk
//
// Licensed under the EUPL, Version 1.2 or – as soon they will be approved by the European Commission - subsequent versions of the EUPL.
// You may not use this work except in compliance with the License.
// You may obtain a copy of the License at:
// https://joinup.ec.europa.eu/collection/eupl/eupl-text-eupl-12

//! FbHash: similarity hashing for finding near-duplicate files.
//!
//! The `fbhash` binary is a thin command-line front end over [`fbhash::index`] and
//! [`fbhash::query`].
//!
//! # Example
//!
//! Index a directory, then find the indexed file most similar to one of them:
//!
//! ```
//! use fbhash::fbhash::index::index_paths;
//! use fbhash::fbhash::query::open_state_and_database;
//! use fbhash::fbhash::similarities::ranked_search;
//! use fbhash::fbhash::utils::{Configuration, OutputFormat};
//! use indicatif::ProgressBar;
//!
//! # fn main() -> std::io::Result<()> {
//! let dir = tempfile::tempdir()?;
//! let corpus = dir.path().join("corpus");
//! std::fs::create_dir(&corpus)?;
//! std::fs::write(corpus.join("fox.txt"), "the quick brown fox jumps over the lazy dog")?;
//! std::fs::write(corpus.join("lorem.txt"), "lorem ipsum dolor sit amet, consectetur")?;
//! std::fs::write(corpus.join("rust.txt"), "fearless concurrency without data races")?;
//!
//! let config = Configuration::new(OutputFormat::Json, true);
//! let state = dir.path().join("state.json");
//! let database = dir.path().join("database.json");
//! index_paths(&[&corpus], &state, &database, &config)?;
//!
//! let (collection, documents) = open_state_and_database(&state, &database, &config)?;
//! let digest = collection.compute_digest(corpus.join("fox.txt"))?;
//! let best = ranked_search(&digest, &documents, 1, &ProgressBar::hidden());
//! assert!(best[0].1.file.ends_with("fox.txt"));
//! # Ok(())
//! # }
//! ```

#![warn(missing_docs)]

#[cfg(test)]
#[macro_use]
extern crate float_cmp;

/// The command-line interface definition.
pub mod cli;

/// The FbHash implementation: chunking, weighting, indexing and querying.
pub mod fbhash;
