// This file is part of fbhash
//
// Copyright (C) 2025 Erwin J. van Eijk
//
// Licensed under the EUPL, Version 1.2 or – as soon they will be approved by the European Commission - subsequent versions of the EUPL.
// You may not use this work except in compliance with the License.
// You may obtain a copy of the License at:
// https://joinup.ec.europa.eu/collection/eupl/eupl-text-eupl-12

/// Rolling-hash chunking of files into 7-byte window digests.
pub mod chunker;

/// Chunk weighting, document digests and similarity ranking.
pub mod similarities;

/// Indexing directories into a state file and a database file.
pub mod index;

/// Querying an index for the files most similar to a given file.
pub mod query;

/// Output settings and progress bars shared by indexing and querying.
pub mod utils;

#[cfg(test)]
pub mod test_fixtures;
