// This file is part of fbhash
//
// Copyright (C) 2025 Erwin J. van Eijk
//
// Licensed under the EUPL, Version 1.2 or – as soon they will be approved by the European Commission - subsequent versions of the EUPL.
// You may not use this work except in compliance with the License.
// You may obtain a copy of the License at:
// https://joinup.ec.europa.eu/collection/eupl/eupl-text-eupl-12

use indicatif::{ProgressBar, ProgressStyle};

/// The on-disk format of the state and database files.
#[derive(Clone, Debug, Copy)]
pub enum OutputFormat {
    /// JSON: the state as one document, the database as one document per line.
    Json,
    /// [postcard](https://docs.rs/postcard), a compact binary encoding.
    Binary,
}

/// Settings shared by indexing and querying.
#[derive(Clone, Debug, Copy)]
pub struct Configuration {
    /// The format of the state and database files.
    pub output_format: OutputFormat,
    /// Hide progress bars and status messages.
    pub quiet: bool,
}

impl Configuration {
    /// A configuration with the given format and quietness.
    #[allow(dead_code)]
    pub fn new(output_format: OutputFormat, quiet: bool) -> Configuration {
        Configuration {
            output_format,
            quiet,
        }
    }
}

/// A progress bar of `size` steps, hidden when `config.quiet` is set.
pub fn create_progress_bar(size: u64, config: &Configuration) -> ProgressBar {
    if !config.quiet {
        let style = ProgressStyle::default_bar()
            .template("[{elapsed_precise} {eta}] {bar:40.cyan/blue} {pos:>7}/{len:7} {msg}")
            .expect("the progress bar template is valid");
        ProgressBar::new(size).with_style(style)
    } else {
        ProgressBar::hidden()
    }
}
