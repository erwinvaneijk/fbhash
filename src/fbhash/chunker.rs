// This file is part of fbhash
//
// Copyright (C) 2025 Erwin J. van Eijk
//
// Licensed under the EUPL, Version 1.2 or – as soon they will be approved by the European Commission - subsequent versions of the EUPL.
// You may not use this work except in compliance with the License.
// You may obtain a copy of the License at:
// https://joinup.ec.europa.eu/collection/eupl/eupl-text-eupl-12

use std::fs::File;
use std::io::Read;

const CHUNK_SIZE: usize = 7;
const A: u64 = 255;
const MODULUS: u64 = 801385653117583579;

/// The digest of one 7-byte window of a file.
#[derive(Clone, Debug, Copy)]
pub struct Chunk {
    /// The Rabin-Karp rolling hash of the window.
    pub digest: u64,
}

/// The current 7-byte window and the state needed to roll its hash forward.
#[derive(Debug)]
pub struct ChunkContent {
    current_number: usize,
    content: Vec<u8>,
    max_a: u64,
}

impl ChunkContent {
    /// An all-zero window.
    #[allow(dead_code)]
    pub fn new() -> ChunkContent {
        ChunkContent {
            current_number: 0,
            content: vec![0; CHUNK_SIZE],
            max_a: A.pow(CHUNK_SIZE as u32),
        }
    }

    /// Fill the window with the first 7 bytes and return their digest.
    ///
    /// Panics if `v` is not exactly 7 bytes long.
    pub fn setup(&mut self, v: &[u8]) -> Chunk {
        self.content.copy_from_slice(v);
        Chunk {
            digest: self.compute_digest(),
        }
    }

    /// Slide the window one byte, appending `new_byte`, and return the new digest.
    /// `previous` is the digest of the window before the slide.
    pub fn update(&mut self, previous: u64, new_byte: u8) -> Chunk {
        // Shift everything one byte to the left
        let first_byte = self.content[0];
        self.content.copy_within(1.., 0);
        self.content[CHUNK_SIZE - 1] = new_byte;
        self.current_number += 1;
        let new_digest = self.rehash_digest(previous, first_byte, new_byte);
        Chunk { digest: new_digest }
    }

    fn rehash_digest(&mut self, digest: u64, old_byte: u8, new_byte: u8) -> u64 {
        let b_i = old_byte as u64;
        let b_k = new_byte as u64;
        //((A * digest).wrapping_sub(b_i * A.pow(k)) + b_k) % MODULUS
        ((A * digest).wrapping_sub(b_i * self.max_a) + b_k) % MODULUS
    }

    fn compute_digest(&mut self) -> u64 {
        let mut h = 0;
        let mut k: u32 = CHUNK_SIZE as u32;
        for e in &self.content {
            let elem = *e as u64;
            h = (h + elem * A.pow(k - 1)) % MODULUS;
            k -= 1;
        }
        h
    }
}

impl Default for ChunkContent {
    fn default() -> Self {
        Self::new()
    }
}

/// Iterates over the digests of every 7-byte window of a file (or any other reader), in
/// order. Input shorter than 7 bytes yields nothing.
#[derive(Debug)]
pub struct ChunkIterator<R = File> {
    file: R,
    chunk_content: ChunkContent,
    // The option is None when not yet completed
    last_chunk: Option<Chunk>,
}

impl<R: Read> ChunkIterator<R> {
    /// Iterate over the windows of `file`, read from its current position.
    #[allow(dead_code)]
    pub fn new(file: R) -> ChunkIterator<R> {
        ChunkIterator {
            file,
            chunk_content: ChunkContent::new(),
            last_chunk: None,
        }
    }
}

impl<R: Read> Iterator for ChunkIterator<R> {
    type Item = Chunk;

    fn next(&mut self) -> Option<Chunk> {
        match self.last_chunk {
            None => {
                let mut initial_content = vec![0; CHUNK_SIZE];
                if self.file.read_exact(&mut initial_content).is_ok() {
                    let chunk = self.chunk_content.setup(&initial_content);
                    self.last_chunk = Some(chunk);
                    Some(chunk)
                } else {
                    None
                }
            }
            Some(last_chunk) => {
                let mut b: Vec<u8> = vec![1];
                match self.file.read(&mut b) {
                    Ok(0) => None,
                    Ok(..) => {
                        let previous_digest = last_chunk.digest;
                        let new_value = self.chunk_content.update(previous_digest, b[0]);
                        self.last_chunk = Some(new_value);
                        //let new_value = self.chunk_content.update(0, b[0]);
                        Some(new_value)
                    }
                    Err(_) => None,
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{ChunkContent, ChunkIterator, A, CHUNK_SIZE, MODULUS};
    use pretty_assertions::{assert_eq, assert_ne};
    use proptest::prelude::*;
    use std::fs::File;
    use std::io::{self, Write};
    use tempfile::NamedTempFile;

    fn write_temp_file(contents: &[u8]) -> io::Result<NamedTempFile> {
        let mut file = NamedTempFile::new()?;
        file.write_all(contents)?;
        file.flush()?;
        Ok(file)
    }

    #[test]
    fn test_first_chunk_from_zero_file() -> io::Result<()> {
        let file = write_temp_file(&vec![0u8; 512])?;
        let mut chunk_iterator = ChunkIterator::new(File::open(file.path())?);
        let chunk = chunk_iterator.next().unwrap();
        assert_eq!(chunk.digest, 0);
        Ok(())
    }

    #[test]
    fn test_get_all_chunks_from_zero_file() -> io::Result<()> {
        let file = write_temp_file(&vec![0u8; 512])?;
        let chunk_iterator = ChunkIterator::new(File::open(file.path())?);
        let chunks: Vec<_> = chunk_iterator.collect();
        assert_eq!(chunks.len(), 512 - 6);
        for chunk in chunks.iter() {
            assert_eq!(chunk.digest, 0);
        }
        Ok(())
    }

    /// The digests of every chunk the iterator yields for a file with `contents`.
    fn chunk_digests(contents: &[u8]) -> io::Result<Vec<u64>> {
        let file = write_temp_file(contents)?;
        Ok(ChunkIterator::new(File::open(file.path())?)
            .map(|chunk| chunk.digest)
            .collect())
    }

    /// The window digest computed from scratch (Horner form), independent of the
    /// rolling update.
    fn naive_digest(window: &[u8]) -> u64 {
        window
            .iter()
            .fold(0, |digest, &byte| (digest * A + u64::from(byte)) % MODULUS)
    }

    // Digests computed by the Python reference implementation (ninostephen/fbhash,
    // `rollHash` on a single window), pinning the base, modulus and power order.
    #[test]
    fn test_window_digests_match_the_python_reference() -> io::Result<()> {
        assert_eq!(chunk_digests(b"QWERTYU")?, vec![22364398602707005]);
        assert_eq!(chunk_digests(b"abcdefg")?, vec![26775457943052388]);
        assert_eq!(chunk_digests(b"zzzzzzz")?, vec![33674982375068282]);
        Ok(())
    }

    #[test]
    fn test_files_shorter_than_the_window_have_no_chunks() -> io::Result<()> {
        for size in 0..CHUNK_SIZE {
            assert!(
                chunk_digests(&vec![0x5a; size])?.is_empty(),
                "size {}",
                size
            );
        }
        Ok(())
    }

    #[test]
    fn test_file_of_exactly_one_window_has_one_chunk() -> io::Result<()> {
        let contents = [0x01, 0x80, 0xff, 0x00, 0x7f, 0xfe, 0x10];
        assert_eq!(chunk_digests(&contents)?, vec![naive_digest(&contents)]);
        Ok(())
    }

    #[test]
    fn test_file_of_n_bytes_has_n_minus_six_chunks() -> io::Result<()> {
        for (size, expected_chunks) in [(8, 2), (9, 3), (10, 4)] {
            let contents: Vec<u8> = (0..size).map(|i| (i * 37) as u8).collect();
            assert_eq!(
                chunk_digests(&contents)?.len(),
                expected_chunks,
                "size {size}"
            );
        }
        Ok(())
    }

    #[test]
    fn test_every_byte_value_matches_naive_digest() -> io::Result<()> {
        let contents: Vec<u8> = (0..=u8::MAX).collect();
        let expected: Vec<u64> = contents.windows(CHUNK_SIZE).map(naive_digest).collect();

        let digests = chunk_digests(&contents)?;

        assert_eq!(digests.len(), 250);
        assert_eq!(digests, expected);
        Ok(())
    }

    #[test]
    fn test_repeated_high_bytes_match_naive_digest() -> io::Result<()> {
        let contents = [0xffu8; 64];
        let digests = chunk_digests(&contents)?;
        assert_eq!(digests, vec![naive_digest(&contents[..CHUNK_SIZE]); 64 - 6]);
        Ok(())
    }

    #[test]
    fn test_changing_the_last_byte_changes_only_the_second_chunk() -> io::Result<()> {
        let first = chunk_digests(&[1, 2, 3, 4, 5, 6, 7, 8])?;
        let second = chunk_digests(&[1, 2, 3, 4, 5, 6, 7, 9])?;

        assert_eq!(first[0], second[0]);
        assert_ne!(first[1], second[1]);
        Ok(())
    }

    #[test]
    fn test_get_three_chunks_from_yes_file() -> io::Result<()> {
        // generate alternating y\n pattern 512 bytes
        let pattern = b"y\n";
        let mut data = Vec::new();
        for _ in 0..256 {
            data.extend_from_slice(pattern);
        }
        let file = write_temp_file(&data)?;
        let mut chunk_iterator = ChunkIterator::new(File::open(file.path())?);
        let chunk0 = chunk_iterator.next().unwrap();
        assert_eq!(chunk0.digest, 33279275454869446);
        let chunk1 = chunk_iterator.next().unwrap();
        assert_eq!(chunk1.digest, 2879926931474365);
        let chunk2 = chunk_iterator.next().unwrap();
        assert_eq!(chunk2.digest, 33279275454869446);
        Ok(())
    }

    #[test]
    fn test_get_all_chunks_from_yes_file() -> io::Result<()> {
        let pattern = b"y\n";
        let mut data = Vec::new();
        for _ in 0..256 {
            data.extend_from_slice(pattern);
        }
        let file = write_temp_file(&data)?;
        let chunk_iterator = ChunkIterator::new(File::open(file.path())?);
        let chunks: Vec<_> = chunk_iterator.collect();
        assert_eq!(chunks.len(), 512 - 6);
        for (i, chunk) in chunks.iter().enumerate() {
            if i % 2 == 0 {
                assert_eq!(chunk.digest, 33279275454869446);
            } else {
                assert_eq!(chunk.digest, 2879926931474365);
            }
        }
        Ok(())
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(256))]

        #[test]
        fn prop_chunk_stream_matches_naive_digests(
            contents in proptest::collection::vec(any::<u8>(), 0..=200)
        ) {
            let expected: Vec<u64> = contents.windows(CHUNK_SIZE).map(naive_digest).collect();
            prop_assert_eq!(chunk_digests(&contents)?, expected);
        }

        #[test]
        fn prop_rolling_update_matches_naive_digest_of_next_window(
            contents in proptest::collection::vec(any::<u8>(), CHUNK_SIZE + 1..=200)
        ) {
            let mut chunk_content = ChunkContent::new();
            let mut digest = chunk_content.setup(&contents[..CHUNK_SIZE]).digest;
            for (offset, &byte) in contents[CHUNK_SIZE..].iter().enumerate() {
                digest = chunk_content.update(digest, byte).digest;
                let window = &contents[offset + 1..offset + 1 + CHUNK_SIZE];
                prop_assert_eq!(digest, naive_digest(window));
            }
        }
    }
}
