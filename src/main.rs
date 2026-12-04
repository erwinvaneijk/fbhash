// This file is part of fbhash
//
// Copyright (C) 2025 Erwin J. van Eijk
//
// Licensed under the EUPL, Version 1.2 or – as soon they will be approved by the European Commission - subsequent versions of the EUPL.
// You may not use this work except in compliance with the License.
// You may obtain a copy of the License at:
// https://joinup.ec.europa.eu/collection/eupl/eupl-text-eupl-12

use fbhash::cli::build_cli;
use fbhash::fbhash::index::index_paths;
use fbhash::fbhash::query::query_for_results;
use fbhash::fbhash::utils::{Configuration, OutputFormat};
use std::path::PathBuf;

fn main() -> std::io::Result<()> {
    let matches = build_cli().get_matches();

    let output_format = if matches.get_flag("binary") {
        OutputFormat::Binary
    } else {
        OutputFormat::Json
    };
    let quiet =
        matches.get_flag("quiet") || !console::user_attended() || !console::user_attended_stderr();
    let config = Configuration::new(output_format, quiet);

    if let Some(subcommand_matches) = matches.subcommand_matches("index") {
        let paths: Vec<&PathBuf> = subcommand_matches
            .get_many::<PathBuf>("INPUT")
            .expect("clap requires INPUT")
            .collect::<Vec<&PathBuf>>();
        let output_state_file = subcommand_matches
            .get_one::<PathBuf>("state")
            .expect("--state has a default");
        let results_file = subcommand_matches
            .get_one::<PathBuf>("database")
            .expect("--database has a default");

        index_paths(paths.as_slice(), output_state_file, results_file, &config)?;
    } else if let Some(query_subcommand_matches) = matches.subcommand_matches("query") {
        let files: Vec<&PathBuf> = query_subcommand_matches
            .get_many::<PathBuf>("FILE_TO_QUERY")
            .expect("clap requires FILE_TO_QUERY")
            .collect::<Vec<&PathBuf>>();
        let database_path = query_subcommand_matches
            .get_one::<PathBuf>("database")
            .expect("--database has a default");
        let state_path = query_subcommand_matches
            .get_one::<PathBuf>("state")
            .expect("--state has a default");
        let number_of_results = *query_subcommand_matches
            .get_one::<usize>("RESULT_SIZE")
            .expect("-n has a default");
        query_for_results(
            state_path,
            database_path,
            &files,
            number_of_results,
            &config,
        )?;
    }
    Ok(())
}
