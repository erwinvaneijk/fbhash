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

#[derive(Clone, Debug, Copy)]
pub struct Chunk {
    pub digest: u64,
}

#[derive(Debug)]
pub struct ChunkContent {
    current_number: usize,
    content: Vec<u8>,
    max_a: u64,
}

impl ChunkContent {
    #[allow(dead_code)]
    pub fn new() -> ChunkContent {
        ChunkContent {
            current_number: 0,
            content: vec![0; CHUNK_SIZE],
            max_a: A.pow(CHUNK_SIZE as u32),
        }
    }

    //
    // Initialize the content with the first bytes
    //
    pub fn setup(&mut self, v: &[u8]) -> Chunk {
        self.content.copy_from_slice(v);
        Chunk {
            digest: self.compute_digest(),
        }
    }

    /*
     * Compute the new digest, starting with previous.
     */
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

#[derive(Debug)]
pub struct ChunkIterator {
    file: File,
    chunk_content: ChunkContent,
    // The option is None when not yet completed
    last_chunk: Option<Chunk>,
}

impl ChunkIterator {
    #[allow(dead_code)]
    pub fn new(file: File) -> ChunkIterator {
        ChunkIterator {
            file,
            chunk_content: ChunkContent::new(),
            last_chunk: None,
        }
    }
}

impl Iterator for ChunkIterator {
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
            Some(_) => {
                let mut b: Vec<u8> = vec![1];
                match self.file.read(&mut b) {
                    Ok(0) => None,
                    Ok(..) => {
                        let previous_digest = self.last_chunk.unwrap().digest;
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
    use super::ChunkIterator;
    use pretty_assertions::assert_eq;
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

    #[test]
    fn test_zero_length_file() -> io::Result<()> {
        let file = write_temp_file(&[])?;
        let chunk_iterator = ChunkIterator::new(File::open(file.path())?);
        let chunks: Vec<_> = chunk_iterator.collect();
        assert_eq!(chunks.len(), 0);
        Ok(())
    }

    #[test]
    fn test_small_sizes() -> io::Result<()> {
        for size in 0..7 {
            let file = write_temp_file(&vec![0u8; size])?;
            let iterator = ChunkIterator::new(File::open(file.path())?);
            let chunks: Vec<_> = iterator.collect();
            assert_eq!(chunks.len(), 0);
        }
        // size 7
        let file = write_temp_file(&[0u8; 7])?;
        let mut iterator = ChunkIterator::new(File::open(file.path())?);
        let chunk = iterator.next().unwrap();
        assert_eq!(chunk.digest, 0);
        assert!(iterator.next().is_none());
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
}
