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

#[cfg(test)]
#[macro_use]
extern crate float_cmp;

pub mod fbhash;
