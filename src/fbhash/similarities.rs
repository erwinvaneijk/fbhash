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
use std::path::Path;

pub fn file_to_chunks(file: File) -> Vec<u64> {
    let chunk_iterator = ChunkIterator::new(file);
    let chunks: Vec<u64> = chunk_iterator.into_iter().map(|e| e.digest).collect();
    chunks
}

pub fn compute_document_frequencies(doc: &[u64]) -> BTreeMap<&u64, usize> {
    let mut hmf: BTreeMap<&u64, usize> = BTreeMap::new();
    for chunk in doc {
        hmf.entry(chunk).and_modify(|e| *e += 1).or_insert(1);
    }
    hmf
}

pub fn compute_document(file_name: &str) -> io::Result<(Document, HashMap<u64, usize>)> {
    let file = File::open(file_name)?;
    let chunks = file_to_chunks(file);
    let mut file_frequencies: HashMap<u64, usize> = HashMap::new();
    for chunk in chunks.clone() {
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

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Document {
    pub file: String,
    pub chunks: Vec<u64>,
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

#[derive(Serialize, Deserialize, Debug, Default, PartialEq, Eq)]
pub struct DocumentCollection {
    files: BTreeSet<String>,
    // Ordering is important, as it determines the order of the digests that
    // are created for the file contents.
    // Using HashBuildHasher enables that insertion order stays the same.
    // TODO:
    // Determine if it's more beneficial to replace it with a strictly ordered data structure
    // in the first place, and take the overhead as a calculated downside.
    collection_digests: BTreeMap<u64, usize>,
}

impl DocumentCollection {
    pub fn new() -> DocumentCollection {
        DocumentCollection {
            files: BTreeSet::new(),
            collection_digests: BTreeMap::default(),
        }
    }

    pub fn get_files(&self) -> &BTreeSet<String> {
        &self.files
    }

    pub fn number_of_files(&self) -> usize {
        self.files.len()
    }

    pub fn copy(&self) -> DocumentCollection {
        DocumentCollection {
            files: self.files.clone(),
            collection_digests: self.collection_digests.clone(),
        }
    }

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

    #[allow(dead_code)]
    pub fn add_file(&mut self, name: &str) -> io::Result<Option<Document>> {
        if !self.exists_file(name) {
            match compute_document(name) {
                Ok((document, file_frequencies)) => {
                    // Update internal state.
                    for (k, v) in file_frequencies {
                        self.collection_digests
                            .entry(k)
                            .and_modify(|e| *e += v)
                            .or_insert(v);
                    }
                    self.files.insert(name.to_string());
                    Ok(Some(document))
                }
                Err(v) => Err(v),
            }
        } else {
            Ok(None)
        }
    }

    pub fn update_collection(
        &mut self,
        frequencies: &HashMap<u64, usize>,
        names: &[String],
    ) -> usize {
        for (k, v) in frequencies.iter() {
            self.collection_digests
                .entry(*k)
                .and_modify(|e| *e += v)
                .or_insert(*v);
        }
        self.files.extend(names.iter().cloned());
        self.collection_digests.len()
    }

    pub fn exists_file(&self, name: &str) -> bool {
        self.files.contains(name)
    }

    pub fn compute_digest(&self, name: impl AsRef<Path>) -> io::Result<Vec<(u64, f64)>> {
        let file = File::open(name)?;
        let document: Vec<u64> = file_to_chunks(file);
        Ok(self.compute_document_digest(&document))
    }

    fn compute_chunk_weight(&self, chunk: u64, frequency: usize) -> Option<f64> {
        if frequency == 0 {
            None
        } else {
            let entry = self.collection_digests.get(&chunk);
            match entry {
                None => None,
                Some(value) => {
                    let count = *value as f64;
                    if *value > 0 && frequency > 0 {
                        let n = self.collection_digests.len() as f64;
                        let doc_weight = (n / count).log10();
                        // Avoid getting infinity as an answer, as it will not serialize well with json
                        let chunk_weight = (1.0_f64 + frequency as f64).log10();
                        Some(doc_weight * chunk_weight)
                    } else {
                        None
                    }
                }
            }
        }
    }

    pub fn compute_document_digest(&self, doc: &[u64]) -> Vec<(u64, f64)> {
        // The following is correct according to the paper
        // let frequencies = compute_document_frequencies(doc.clone());
        // doc.into_iter().map(|chunk| self.compute_chunk_weight(chunk, frequencies.count(&chunk))).collect()
        // This is correct according to my understanding of how TF/IDF works.
        // Because hashed_doc gets a BTreeMap, it is in sorted order. And because of that
        // it will also have the same order as the internal state chunks.
        let hashed_doc = compute_document_frequencies(doc);
        let digest = hashed_doc
            .iter()
            .map(|(chunk, count)| (chunk, self.compute_chunk_weight(**chunk, *count)))
            .filter(|(_, v)| v.is_some())
            .map(|(k, v)| (**k, v.unwrap()))
            .collect();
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
        self.score.partial_cmp(&other.score).unwrap()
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

//
// Compute the cosine similarity between these two vectors,
// it is assumed that the index in the vectors is sorted
//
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
        |(norm_a, norm_b, norm_prod), (n1, n2)| {
            if n1.is_some() && n2.is_some() {
                (
                    norm_a + n1.unwrap() * n1.unwrap(),
                    norm_b + n2.unwrap() * n2.unwrap(),
                    norm_prod + n1.unwrap() * n2.unwrap(),
                )
            } else if n1.is_some() {
                (norm_a + n1.unwrap() * n1.unwrap(), norm_b, norm_prod)
            } else {
                (norm_a, norm_b + n2.unwrap() * n2.unwrap(), norm_prod)
            }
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
    /// Chunk totals over the collection: 1 -> 2, 2 -> 2, 3 -> 1.
    fn two_document_collection() -> DocumentCollection {
        let mut collection = DocumentCollection::new();
        let first: HashMap<u64, usize> = HashMap::from([(1, 2), (2, 1)]);
        let second: HashMap<u64, usize> = HashMap::from([(2, 1), (3, 1)]);
        collection.update_collection(&first, &[String::from("first.bin")]);
        collection.update_collection(&second, &[String::from("second.bin")]);
        collection
    }

    // Pins the weighting as implemented, which differs from the README/paper:
    // weight = log10(N / total) * log10(1 + f), where N is the number of *distinct chunks*
    // in the collection (here 3), total is how often the chunk occurs in the whole
    // collection, and f is how often it occurs in the document. The paper uses the number
    // of documents for N, the number of documents containing the chunk for total, and
    // 1 + log10(f) for the document part.
    #[test]
    fn test_chunk_weights_match_hand_computed_values() {
        let collection = two_document_collection();
        let shared_chunk_idf = (3.0_f64 / 2.0).log10();
        let rare_chunk_idf = (3.0_f64 / 1.0).log10();

        let first = collection.compute_document_digest(&[1, 1, 2]);
        let second = collection.compute_document_digest(&[2, 3]);

        let expected_first = [
            (1, shared_chunk_idf * 3.0_f64.log10()),
            (2, shared_chunk_idf * 2.0_f64.log10()),
        ];
        let expected_second = [
            (2, shared_chunk_idf * 2.0_f64.log10()),
            (3, rare_chunk_idf * 2.0_f64.log10()),
        ];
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
    fn test_chunks_unknown_to_the_collection_get_no_weight() {
        let collection = two_document_collection();
        assert_eq!(collection.compute_document_digest(&[9, 9, 10]), vec![]);
    }

    #[test]
    fn test_chunk_occurring_more_often_than_distinct_chunks_gets_negative_weight() {
        // Chunk 1 occurs 4 times while the collection has 2 distinct chunks: log10(2/4) < 0.
        let mut collection = DocumentCollection::new();
        let frequencies: HashMap<u64, usize> = HashMap::from([(1, 4), (2, 1)]);
        collection.update_collection(&frequencies, &[String::from("only.bin")]);

        let digest = collection.compute_document_digest(&[1, 1, 1, 1, 2]);

        assert_eq!(digest[0].0, 1);
        assert!(digest[0].1 < 0.0);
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
                (2879926931474365, -5.055178171138189),
                (33279275454869446, -5.055178171138189),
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
                Token::U64(506),
                Token::U64(2879926931474365),
                Token::U64(253),
                Token::U64(33279275454869446),
                Token::U64(253),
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
                Token::U64(253),
                Token::U64(33279275454869446),
                Token::U64(253),
                Token::U64(0),
                Token::U64(506),
                Token::MapEnd,
                Token::StructEnd,
            ],
        );
        Ok(())
    }
}
