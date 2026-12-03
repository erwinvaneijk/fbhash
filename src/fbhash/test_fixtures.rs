// This file is part of fbhash
//
// Copyright (C) 2025 Erwin J. van Eijk
//
// Licensed under the EUPL, Version 1.2 or – as soon they will be approved by the European Commission - subsequent versions of the EUPL.
// You may not use this work except in compliance with the License.
// You may obtain a copy of the License at:
// https://joinup.ec.europa.eu/collection/eupl/eupl-text-eupl-12

//! Unit-test fixtures written to a temporary directory, so unit tests depend neither on
//! the working directory nor on the checked-in `testdata/` (kept for the CLI tests).

use std::fs;
use std::io;
use std::path::Path;
use tempfile::TempDir;

/// 512 bytes of `y\n`: two distinct chunk digests, alternating.
pub const YES_FILE: &str = "testfile-yes.bin";
/// 512 zero bytes: a single chunk digest (0).
pub const ZERO_FILE: &str = "testfile-zero.bin";
/// An empty file: no chunks.
pub const EMPTY_FILE: &str = "testfile-zero-length";

/// A temporary directory holding the three fixture files; removed on drop.
pub struct Fixtures {
    dir: TempDir,
}

impl Fixtures {
    /// Create a temporary directory and write the fixture files into it.
    pub fn new() -> io::Result<Fixtures> {
        let dir = tempfile::tempdir()?;
        fs::write(dir.path().join(YES_FILE), b"y\n".repeat(256))?;
        fs::write(dir.path().join(ZERO_FILE), [0u8; 512])?;
        fs::write(dir.path().join(EMPTY_FILE), [])?;
        Ok(Fixtures { dir })
    }

    /// The directory that holds the fixture files.
    pub fn dir(&self) -> &Path {
        self.dir.path()
    }

    /// The full path of fixture `name`, as the file name string the library stores.
    pub fn path(&self, name: &str) -> String {
        self.dir.path().join(name).to_string_lossy().into_owned()
    }
}
