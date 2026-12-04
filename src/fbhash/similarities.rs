// This file is part of fbhash
//
// Copyright (C) 2025 Erwin J. van Eijk
//
// Licensed under the EUPL, Version 1.2 or – as soon they will be approved by the European Commission - subsequent versions of the EUPL.
// You may not use this work except in compliance with the License.
// You may obtain a copy of the License at:
// https://joinup.ec.europa.eu/collection/eupl/eupl-text-eupl-12

use crate::fbhash::chunker::ChunkIterator;
use hashbrown::HashMap;
use indicatif::ProgressBar;
use ordered_float::OrderedFloat;
use serde::{Deserialize, Serialize};
use std::cmp::{Ordering, Reverse};
use std::collections::{BTreeMap, BTreeSet, BinaryHeap};
use std::fs::File;
use std::io;
use std::io::BufReader;
use std::path::Path;

/// The digests of all 7-byte windows of `file`, in file order.
pub fn file_to_chunks(file: File) -> Vec<u64> {
    let chunk_iterator = ChunkIterator::new(BufReader::new(file));
    let chunks: Vec<u64> = chunk_iterator.into_iter().map(|e| e.digest).collect();
    chunks
}

/// How often each window digest occurs in `file`, counted while reading, so memory grows
/// with the number of distinct windows rather than with the file size.
pub fn file_frequencies(file: File) -> HashMap<u64, usize> {
    let mut frequencies: HashMap<u64, usize> = HashMap::new();
    for chunk in ChunkIterator::new(BufReader::new(file)) {
        *frequencies.entry(chunk.digest).or_insert(0) += 1;
    }
    frequencies
}

/// How often each digest occurs in `doc`, ordered by digest.
pub fn compute_document_frequencies(doc: &[u64]) -> BTreeMap<&u64, usize> {
    let mut hmf: BTreeMap<&u64, usize> = BTreeMap::new();
    for chunk in doc {
        hmf.entry(chunk).and_modify(|e| *e += 1).or_insert(1);
    }
    hmf
}

/// Read `file_name` into a [`Document`] without a digest, together with how often each
/// chunk occurs in it.
pub fn compute_document(file_name: &str) -> io::Result<(Document, HashMap<u64, usize>)> {
    let file = File::open(file_name)?;
    let chunks = file_to_chunks(file);
    let mut file_frequencies: HashMap<u64, usize> = HashMap::new();
    for &chunk in &chunks {
        file_frequencies
            .entry(chunk)
            .and_modify(|e| *e += 1)
            .or_insert(1);
    }

    let doc = Document {
        file: file_name.to_string(),
        chunks,
        digest: vec![],
    };
    Ok((doc, file_frequencies))
}

/// An indexed file. Two documents are equal when their file names are equal.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Document {
    /// The file name as it was given to the indexer.
    pub file: String,
    /// The window digests of the file; emptied once the digest is computed.
    pub chunks: Vec<u64>,
    /// The FbHash digest: `(chunk, score)` pairs ordered by chunk.
    pub digest: Vec<(u64, f64)>,
}

impl PartialEq for Document {
    fn eq(&self, other: &Self) -> bool {
        self.file == other.file
    }
}

impl Eq for Document {}

impl std::hash::Hash for Document {
    fn hash<H>(&self, h: &mut H)
    where
        H: std::hash::Hasher,
    {
        self.file.hash(h);
    }
}

/// The indexed file names and, per chunk, how many of those files contain it. This is
/// what the state file stores; chunk scores are computed against it.
#[derive(Serialize, Deserialize, Debug, Default, PartialEq, Eq)]
pub struct DocumentCollection {
    files: BTreeSet<String>,
    // For each chunk digest, the number of indexed documents that contain it (the
    // paper's document frequency, df).
    // Ordering is important, as it determines the order of the digests that
    // are created for the file contents.
    // Using HashBuildHasher enables that insertion order stays the same.
    // TODO:
    // Determine if it's more beneficial to replace it with a strictly ordered data structure
    // in the first place, and take the overhead as a calculated downside.
    collection_digests: BTreeMap<u64, usize>,
}

impl DocumentCollection {
    /// An empty collection.
    pub fn new() -> DocumentCollection {
        DocumentCollection {
            files: BTreeSet::new(),
            collection_digests: BTreeMap::default(),
        }
    }

    /// The names of the indexed files.
    pub fn get_files(&self) -> &BTreeSet<String> {
        &self.files
    }

    /// The number of indexed files.
    pub fn number_of_files(&self) -> usize {
        self.files.len()
    }

    /// A deep copy of the collection.
    pub fn copy(&self) -> DocumentCollection {
        DocumentCollection {
            files: self.files.clone(),
            collection_digests: self.collection_digests.clone(),
        }
    }

    /// Merge `other` into this collection, adding its document frequencies.
    #[allow(dead_code)]
    pub fn extend(&mut self, other: &DocumentCollection) {
        self.files.extend(other.files.iter().cloned());
        for (k, v) in &other.collection_digests {
            self.collection_digests
                .entry(*k)
                .and_modify(|e| *e += v)
                .or_insert(*v);
        }
    }

    /// Index the file `name`. Returns its document (without a digest), or `None` if
    /// it was already indexed.
    #[allow(dead_code)]
    pub fn add_file(&mut self, name: &str) -> io::Result<Option<Document>> {
        if !self.exists_file(name) {
            match compute_document(name) {
                Ok((document, file_frequencies)) => {
                    self.update_collection(&file_frequencies, &[name.to_string()]);
                    Ok(Some(document))
                }
                Err(v) => Err(v),
            }
        } else {
            Ok(None)
        }
    }

    /// Count the chunks of one document, given as its chunk `frequencies`, and record
    /// `names` as indexed. Returns the number of distinct chunks in the collection.
    pub fn update_collection(
        &mut self,
        frequencies: &HashMap<u64, usize>,
        names: &[String],
    ) -> usize {
        // Each document counts once per distinct chunk, however often the chunk occurs in it.
        for chunk in frequencies.keys() {
            *self.collection_digests.entry(*chunk).or_insert(0) += 1;
        }
        self.files.extend(names.iter().cloned());
        self.collection_digests.len()
    }

    /// Whether `name` is indexed.
    pub fn exists_file(&self, name: &str) -> bool {
        self.files.contains(name)
    }

    /// Read the file `name` and compute its digest against this collection.
    pub fn compute_digest(&self, name: impl AsRef<Path>) -> io::Result<Vec<(u64, f64)>> {
        let file = File::open(name)?;
        Ok(self.compute_frequencies_digest(&file_frequencies(file)))
    }

    /// The FbHash chunk score from the paper: the chunk weight `1 + log10(f)`, for a chunk
    /// occurring `f` times in the document, times the document weight `log10(N / df)`, with
    /// `N` the number of indexed documents and `df` the number of them containing the chunk.
    /// Chunks that no indexed document contains get no score.
    fn compute_chunk_weight(&self, chunk: u64, frequency: usize) -> Option<f64> {
        let document_frequency = *self.collection_digests.get(&chunk)?;
        if frequency == 0 || document_frequency == 0 {
            return None;
        }
        let document_weight = (self.files.len() as f64 / document_frequency as f64).log10();
        let chunk_weight = 1.0 + (frequency as f64).log10();
        Some(chunk_weight * document_weight)
    }

    /// The digest of a document given as its window digests: a score for each chunk
    /// the collection knows, ordered by chunk. Unknown chunks are left out.
    pub fn compute_document_digest(&self, doc: &[u64]) -> Vec<(u64, f64)> {
        // Because hashed_doc gets a BTreeMap, it is in sorted order. And because of that
        // it will also have the same order as the internal state chunks.
        let hashed_doc = compute_document_frequencies(doc);
        let digest = hashed_doc
            .iter()
            .filter_map(|(chunk, count)| {
                self.compute_chunk_weight(**chunk, *count)
                    .map(|weight| (**chunk, weight))
            })
            .collect();
        digest
    }

    /// The digest of a document given as its chunk `frequencies`, as
    /// [`compute_document_digest`](Self::compute_document_digest) computes it.
    pub fn compute_frequencies_digest(&self, frequencies: &HashMap<u64, usize>) -> Vec<(u64, f64)> {
        let mut digest: Vec<(u64, f64)> = frequencies
            .iter()
            .filter_map(|(&chunk, &count)| {
                self.compute_chunk_weight(chunk, count)
                    .map(|weight| (chunk, weight))
            })
            .collect();
        digest.sort_unstable_by_key(|&(chunk, _)| chunk);
        digest
    }
}

impl std::hash::Hash for DocumentCollection {
    fn hash<H>(&self, h: &mut H)
    where
        H: std::hash::Hasher,
    {
        self.files.iter().for_each(|file| file.hash(h));
        self.collection_digests.iter().for_each(|(k, v)| {
            k.hash(h);
            v.hash(h);
        })
    }
}

struct DocumentScore {
    score: OrderedFloat<f64>,
    document: Document,
}

impl Eq for DocumentScore {}

impl Ord for DocumentScore {
    fn cmp(&self, other: &Self) -> Ordering {
        self.score.cmp(&other.score)
    }
}

impl PartialEq for DocumentScore {
    fn eq(&self, other: &Self) -> bool {
        self.score == other.score
    }
}

impl PartialOrd for DocumentScore {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

/// The `k` documents whose digests are most similar to `doc`, best first, with their
/// cosine similarity. `progress` advances once per document.
pub fn ranked_search(
    doc: &[(u64, f64)],
    documents: &[Document],
    k: usize,
    progress: &ProgressBar,
) -> Vec<(f64, Document)> {
    let mut queue: BinaryHeap<Reverse<DocumentScore>> = BinaryHeap::with_capacity(documents.len());
    documents.iter().for_each(|other_doc| {
        queue.push(Reverse(DocumentScore {
            score: OrderedFloat(cosine_similarity(&other_doc.digest, doc)),
            document: other_doc.clone(),
        }));
        progress.inc(1);
    });
    queue
        .into_sorted_vec()
        .into_iter()
        .take(k)
        .map(|doc_score| (doc_score.0.score.0, doc_score.0.document))
        .collect::<Vec<_>>()
}

/// The cosine similarity of two digests, matching scores by chunk. Returns 0 when
/// either digest has no weight.
pub fn cosine_similarity(vec1: &[(u64, f64)], vec2: &[(u64, f64)]) -> f64 {
    let mut coll: BTreeMap<u64, (Option<f64>, Option<f64>)> =
        vec1.iter().map(|(k, v)| (*k, (Some(*v), None))).collect();

    vec2.iter().for_each(|(k, v)| {
        coll.entry(*k)
            .and_modify(|e| e.1 = Some(*v))
            .or_insert((None, Some(*v)));
    });

    let (norm_a, norm_b, norm_prod) = coll.values().fold(
        (0_f64, 0_f64, 0_f64),
        |(norm_a, norm_b, norm_prod), weights| match *weights {
            (Some(a), Some(b)) => (norm_a + a * a, norm_b + b * b, norm_prod + a * b),
            (Some(a), None) => (norm_a + a * a, norm_b, norm_prod),
            (None, Some(b)) => (norm_a, norm_b + b * b, norm_prod),
            (None, None) => (norm_a, norm_b, norm_prod),
        },
    );
    // A vector without weight (empty or all zeros) has no direction: report no similarity
    // instead of the NaN that 0/0 would give, which would sort above every real score.
    if norm_a == 0.0 || norm_b == 0.0 {
        return 0.0;
    }
    norm_prod / (norm_a.sqrt() * norm_b.sqrt())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fbhash::test_fixtures::{Fixtures, YES_FILE, ZERO_FILE};
    use pretty_assertions::{assert_eq, assert_ne};
    use serde_test::{assert_de_tokens, assert_ser_tokens, assert_tokens, Token};
    use std::fs::File;
    use std::io;

    fn compute_file_frequencies(file: File) -> HashMap<u64, usize> {
        let mut frequency_map: HashMap<u64, usize> = HashMap::new();

        // This is a roundabout way, because HashMapFrequency needs &u64
        file_to_chunks(file).into_iter().for_each(|e| {
            let _ = frequency_map.entry(e).and_modify(|e| *e += 1).or_insert(1);
        });

        frequency_map
    }

    fn compute_scores_from_frequencies(freq_map: &HashMap<u64, usize>) -> HashMap<u64, f64> {
        freq_map
            .into_iter()
            .map(|(k, v)| (*k, 1.0 + (*v as f64).log10()))
            .collect()
    }

    fn compute_document_scores(file: File) -> HashMap<u64, f64> {
        let frequencies = compute_file_frequencies(file);
        compute_scores_from_frequencies(&frequencies)
    }

    #[test]
    fn test_compute_document_frequencies() -> io::Result<()> {
        let fixtures = Fixtures::new()?;
        let f = File::open(fixtures.path(YES_FILE))?;
        let m = compute_file_frequencies(f);

        assert_ne!(m.is_empty(), true);
        assert_eq!(m.len(), 2);
        assert_eq!(*m.get(&2879926931474365).unwrap(), 253);
        assert_eq!(*m.get(&33279275454869446).unwrap(), 253);
        Ok(())
    }

    #[test]
    fn test_compute_document_scores() -> io::Result<()> {
        let fixtures = Fixtures::new()?;
        let f = File::open(fixtures.path(YES_FILE))?;
        let m = compute_document_scores(f);

        assert_eq!(m.is_empty(), false);
        assert_eq!(m.len(), 2);
        match m.get(&2879926931474365) {
            Some(score) => {
                let expected_score: f64 = 1.0 + (253.0_f64).log10();
                assert!(approx_eq!(f64, *score, expected_score, epsilon = 0.001))
            }
            None => panic!("This value should exist"),
        }

        Ok(())
    }

    fn construct_expected_vec() -> Vec<u64> {
        (0..506)
            .map(|i| {
                if i % 2 == 0 {
                    33279275454869446_u64
                } else {
                    2879926931474365_u64
                }
            })
            .collect()
    }

    #[test]
    fn test_update_collection() -> io::Result<()> {
        let fixtures = Fixtures::new()?;
        let name = fixtures.path(YES_FILE);
        let hash: HashMap<u64, usize> = match compute_document(&name.clone()) {
            Ok((_document, file_frequencies)) => file_frequencies,
            Err(_) => HashMap::new(),
        };
        let mut document_collection = DocumentCollection::new();
        document_collection.update_collection(&hash, std::slice::from_ref(&name));

        assert!(document_collection.exists_file(&name.clone()));
        assert!(!document_collection.collection_digests.is_empty());
        let doc_vector = document_collection.compute_digest(&name)?;
        assert_eq!(doc_vector.len(), 2);
        Ok(())
    }

    #[test]
    fn test_document_collection() -> io::Result<()> {
        let fixtures = Fixtures::new()?;
        let name = fixtures.path(YES_FILE);
        let mut document_collection = DocumentCollection::new();
        let result = document_collection.add_file(&name);
        let expected_vec = construct_expected_vec();
        assert!(result.is_ok(), "We should get a document back.");
        let unpacked_result = result.unwrap();
        assert!(unpacked_result.is_some());
        assert_eq!(unpacked_result.unwrap().chunks, expected_vec);
        assert!(document_collection.exists_file(&name));
        let again_result = document_collection.add_file(&name);
        assert!(again_result.is_ok(), "We should get the option back.");
        assert_eq!(again_result.unwrap(), None);
        assert!(!document_collection.collection_digests.is_empty());
        let doc_vector = document_collection.compute_digest(&name)?;
        assert_eq!(doc_vector.len(), 2);
        Ok(())
    }

    #[test]
    fn test_cosine_distance() {
        let vec1 = vec![(0, -1.0), (1, 0.1), (2, 0.2)];
        let vec2 = vec![(0, 1.0), (1, -0.1), (2, -0.2)];
        assert!(approx_eq!(
            f64,
            cosine_similarity(&vec1, &vec1),
            1.0_f64,
            ulps = 2
        ));
        assert!(approx_eq!(
            f64,
            cosine_similarity(&vec1, &vec2),
            -1.0_f64,
            ulps = 2
        ))
    }

    #[test]
    fn test_cosine_similarity_empty_vectors() {
        let non_empty = vec![(1, 0.5), (2, 1.5)];
        assert_eq!(cosine_similarity(&[], &[]), 0.0);
        assert_eq!(cosine_similarity(&[], &non_empty), 0.0);
        assert_eq!(cosine_similarity(&non_empty, &[]), 0.0);
    }

    #[test]
    fn test_cosine_similarity_identical_vectors() {
        let vec1 = vec![(1, 0.5), (2, 1.5), (7, 3.0)];
        assert!(approx_eq!(
            f64,
            cosine_similarity(&vec1, &vec1),
            1.0,
            ulps = 2
        ));
    }

    #[test]
    fn test_cosine_similarity_disjoint_keys() {
        let vec1 = vec![(1, 0.5), (2, 1.5)];
        let vec2 = vec![(3, 0.5), (4, 1.5)];
        assert_eq!(cosine_similarity(&vec1, &vec2), 0.0);
    }

    #[test]
    fn test_cosine_similarity_partial_overlap() {
        // Shared key 2 only: 1*1 / (sqrt(1+1) * sqrt(1+1)) = 0.5
        let vec1 = vec![(1, 1.0), (2, 1.0)];
        let vec2 = vec![(2, 1.0), (3, 1.0)];
        assert!(approx_eq!(
            f64,
            cosine_similarity(&vec1, &vec2),
            0.5,
            ulps = 2
        ));
    }

    #[test]
    fn test_cosine_similarity_zero_weights() {
        let zeros = vec![(1, 0.0), (2, 0.0)];
        let non_zero = vec![(1, 1.0), (2, 2.0)];
        assert_eq!(cosine_similarity(&zeros, &zeros), 0.0);
        assert_eq!(cosine_similarity(&zeros, &non_zero), 0.0);
        assert_eq!(cosine_similarity(&non_zero, &zeros), 0.0);
    }

    /// A collection built from two hand-made documents: `[1, 1, 2]` and `[2, 3]`.
    /// Documents containing each chunk: 1 -> 1, 2 -> 2, 3 -> 1.
    fn two_document_collection() -> DocumentCollection {
        let mut collection = DocumentCollection::new();
        let first: HashMap<u64, usize> = HashMap::from([(1, 2), (2, 1)]);
        let second: HashMap<u64, usize> = HashMap::from([(2, 1), (3, 1)]);
        collection.update_collection(&first, &[String::from("first.bin")]);
        collection.update_collection(&second, &[String::from("second.bin")]);
        collection
    }

    // The paper's weighting: (1 + log10(f)) * log10(N / df), with N = 2 documents here.
    #[test]
    fn test_chunk_weights_match_hand_computed_values() {
        let collection = two_document_collection();
        let rare_chunk_idf = (2.0_f64 / 1.0).log10();

        let first = collection.compute_document_digest(&[1, 1, 2]);
        let second = collection.compute_document_digest(&[2, 3]);

        // Chunk 2 is in both documents, so it carries no weight.
        let expected_first = [(1, (1.0 + 2.0_f64.log10()) * rare_chunk_idf), (2, 0.0)];
        let expected_second = [(2, 0.0), (3, rare_chunk_idf)];
        for (actual, expected) in [(first, expected_first), (second, expected_second)] {
            assert_eq!(actual.len(), expected.len());
            for ((chunk, weight), (expected_chunk, expected_weight)) in actual.iter().zip(expected)
            {
                assert_eq!(*chunk, expected_chunk);
                assert!(
                    approx_eq!(f64, *weight, expected_weight, ulps = 2),
                    "chunk {}: {} != {}",
                    chunk,
                    weight,
                    expected_weight
                );
            }
        }
    }

    #[test]
    fn test_frequencies_digest_matches_chunk_digest() -> io::Result<()> {
        let fixtures = Fixtures::new()?;
        let collection = two_document_collection();
        let chunks = [3, 1, 2, 1, 9];
        let frequencies = HashMap::from([(1, 2), (2, 1), (3, 1), (9, 1)]);

        assert_eq!(
            collection.compute_frequencies_digest(&frequencies),
            collection.compute_document_digest(&chunks)
        );
        assert_eq!(
            file_frequencies(File::open(fixtures.path(YES_FILE))?),
            compute_file_frequencies(File::open(fixtures.path(YES_FILE))?)
        );
        Ok(())
    }

    #[test]
    fn test_chunks_unknown_to_the_collection_get_no_weight() {
        let collection = two_document_collection();
        assert_eq!(collection.compute_document_digest(&[9, 9, 10]), vec![]);
    }

    #[test]
    fn test_frequent_chunks_never_get_negative_weight() {
        // Chunk 1 occurs 4 times in the only document: before the paper's weighting this
        // gave log10(2 / 4) < 0. Now df <= N, so weights are never negative.
        let mut collection = DocumentCollection::new();
        let frequencies: HashMap<u64, usize> = HashMap::from([(1, 4), (2, 1)]);
        collection.update_collection(&frequencies, &[String::from("only.bin")]);
        collection.update_collection(&HashMap::from([(3, 1)]), &[String::from("other.bin")]);

        let digest = collection.compute_document_digest(&[1, 1, 1, 1, 2]);

        assert_eq!(digest.len(), 2);
        assert!(
            digest.iter().all(|(_, weight)| *weight > 0.0),
            "{:?}",
            digest
        );
    }

    #[test]
    fn test_empty_collection_differs_from_one_with_a_file() {
        let mut collection = DocumentCollection::new();
        let frequencies: HashMap<u64, usize> = HashMap::from([(1, 1)]);
        collection.update_collection(&frequencies, &[String::from("a.bin")]);

        assert_ne!(DocumentCollection::new(), collection);
        assert_ne!(collection, DocumentCollection::new());
    }

    #[test]
    fn test_collections_differing_by_one_extra_file_are_not_equal() {
        let frequencies: HashMap<u64, usize> = HashMap::from([(1, 1)]);
        let mut one_file = DocumentCollection::new();
        one_file.update_collection(&frequencies, &[String::from("a.bin")]);
        let mut two_files = DocumentCollection::new();
        two_files.update_collection(
            &frequencies,
            &[String::from("a.bin"), String::from("b.bin")],
        );

        assert_ne!(one_file, two_files);
        assert_ne!(two_files, one_file);
    }

    #[test]
    fn test_collections_differing_by_one_extra_chunk_are_not_equal() {
        let names = [String::from("a.bin")];
        let mut one_chunk = DocumentCollection::new();
        one_chunk.update_collection(&HashMap::from([(1, 1)]), &names);
        let mut two_chunks = DocumentCollection::new();
        two_chunks.update_collection(&HashMap::from([(1, 1), (2, 1)]), &names);

        assert_ne!(one_chunk, two_chunks);
        assert_ne!(two_chunks, one_chunk);
    }

    #[test]
    fn test_identically_built_collections_are_equal() {
        assert_eq!(two_document_collection(), two_document_collection());
    }

    // Pins that Document equality (and hashing) is by file name only, so the same file
    // with different chunks or digest values counts as the same document.
    #[test]
    fn test_documents_are_equal_by_file_name_only() {
        let document = Document {
            file: String::from("a.bin"),
            chunks: vec![1, 2],
            digest: vec![(1, 0.5)],
        };
        let same_name = Document {
            file: String::from("a.bin"),
            chunks: vec![],
            digest: vec![],
        };
        let other_name = Document {
            file: String::from("b.bin"),
            ..document.clone()
        };

        assert_eq!(document, same_name);
        assert_ne!(document, other_name);
    }

    #[test]
    fn test_serialization_of_document() -> io::Result<()> {
        let fixtures = Fixtures::new()?;
        let name = fixtures.path(YES_FILE);
        let mut document_collection = DocumentCollection::new();
        let chunks = document_collection
            .add_file(&name)?
            .expect("file is new to the collection")
            .chunks;
        let digest = document_collection.compute_digest(&name)?;
        let doc = Document {
            file: name,
            chunks,
            digest,
        };

        let serialized = serde_json::to_string(&doc).expect("Document serializes to JSON");
        let deserialized: Document =
            serde_json::from_str(&serialized).expect("Document deserializes from JSON");

        // Document's PartialEq only compares `file`, so check every field.
        assert_eq!(deserialized.file, doc.file);
        assert_eq!(deserialized.chunks, doc.chunks);
        assert_eq!(deserialized.digest, doc.digest);
        assert_eq!(doc.chunks.len(), 506);
        assert_eq!(doc.chunks.first(), Some(&33279275454869446));
        assert_eq!(doc.chunks.last(), Some(&2879926931474365));
        assert_eq!(
            doc.digest,
            vec![
                // The collection holds only this document: N = df = 1, so log10(N / df) = 0.
                (2879926931474365, 0.0),
                (33279275454869446, 0.0),
            ]
        );
        Ok(())
    }

    #[test]
    fn test_document_serialization_structure() {
        let doc = Document {
            file: String::from("example.bin"),
            chunks: vec![1, 2],
            digest: vec![(1, 0.5)],
        };

        assert_tokens(
            &doc,
            &[
                Token::Struct {
                    name: "Document",
                    len: 3,
                },
                Token::Str("file"),
                Token::Str("example.bin"),
                Token::Str("chunks"),
                Token::Seq { len: Some(2) },
                Token::U64(1),
                Token::U64(2),
                Token::SeqEnd,
                Token::Str("digest"),
                Token::Seq { len: Some(1) },
                Token::Tuple { len: 2 },
                Token::U64(1),
                Token::F64(0.5),
                Token::TupleEnd,
                Token::SeqEnd,
                Token::StructEnd,
            ],
        );
    }

    #[test]
    fn test_serialization_document_set_state() -> io::Result<()> {
        let fixtures = Fixtures::new()?;
        let mut document_collection = DocumentCollection::new();
        // Register under the bare file names, so the expected tokens do not depend on
        // the temporary directory.
        for name in [YES_FILE, ZERO_FILE] {
            let (_document, frequencies) = compute_document(&fixtures.path(name))?;
            document_collection.update_collection(&frequencies, &[name.to_string()]);
        }

        assert_ser_tokens(
            &document_collection,
            &[
                Token::Struct {
                    name: "DocumentCollection",
                    len: 2,
                },
                Token::String("files"),
                Token::Seq { len: Some(2) },
                Token::String(YES_FILE),
                Token::String(ZERO_FILE),
                Token::SeqEnd,
                Token::Str("collection_digests"),
                Token::Map { len: Some(3) },
                Token::U64(0),
                Token::U64(1),
                Token::U64(2879926931474365),
                Token::U64(1),
                Token::U64(33279275454869446),
                Token::U64(1),
                Token::MapEnd,
                Token::StructEnd,
            ],
        );
        assert_de_tokens(
            &document_collection,
            &[
                Token::Struct {
                    name: "DocumentCollection",
                    len: 2,
                },
                Token::String("files"),
                Token::Seq { len: Some(2) },
                Token::String(YES_FILE),
                Token::String(ZERO_FILE),
                Token::SeqEnd,
                Token::Str("collection_digests"),
                Token::Map { len: Some(3) },
                Token::U64(2879926931474365),
                Token::U64(1),
                Token::U64(33279275454869446),
                Token::U64(1),
                Token::U64(0),
                Token::U64(1),
                Token::MapEnd,
                Token::StructEnd,
            ],
        );
        Ok(())
    }
}
