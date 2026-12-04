// This file is part of fbhash
//
// Copyright (C) 2026 Erwin J. van Eijk
//
// Licensed under the EUPL, Version 1.2 or – as soon they will be approved by the European Commission - subsequent versions of the EUPL.
// You may not use this work except in compliance with the License.
// You may obtain a copy of the License at:
// https://joinup.ec.europa.eu/collection/eupl/eupl-text-eupl-12

//! The command-line interface definition, kept in the library so argument handling can be
//! unit-tested without spawning the binary.

use clap::{arg, value_parser, Arg, ArgAction, Command};
use std::path::PathBuf;

fn file_arguments() -> Vec<clap::Arg> {
    vec![
        arg!(-d --database <DATABASE_FILE>)
            .value_parser(value_parser!(PathBuf))
            .default_value("database.json"),
        arg!(-s --state <STATE_FILE>)
            .value_parser(value_parser!(PathBuf))
            .default_value("state.json"),
    ]
}

/// The `fbhash` command: global format and quiet flags, and the `index` and `query`
/// subcommands.
pub fn build_cli() -> Command {
    Command::new("fbhash")
        .version(env!("CARGO_PKG_VERSION"))
        .author("Erwin van Eijk")
        .about("Find near duplicates of files")
        .subcommand_required(true)
        .arg(
            arg!(-j --json "Output the results in json format")
                .conflicts_with("binary")
                .action(ArgAction::SetTrue),
        )
        .arg(
            arg!(-b --binary "Output the results in binary format")
                .conflicts_with("json")
                .action(ArgAction::SetTrue),
        )
        .arg(arg!(-q --quiet "Suppress all output but the end result").action(ArgAction::SetTrue))
        .subcommand(
            Command::new("index").args(file_arguments()).arg(
                arg!(<INPUT> ... "Path to directories to process")
                    .required(true)
                    .value_parser(value_parser!(PathBuf))
                    .num_args(1..)
                    .action(ArgAction::Append),
            ),
        )
        .subcommand(
            Command::new("query")
                .arg(
                    Arg::new("RESULT_SIZE")
                        .short('n')
                        .long("number")
                        .required(false)
                        .value_parser(value_parser!(usize))
                        .default_value("5")
                        .help("How many results to return")
                        .action(ArgAction::Set),
                )
                .args(file_arguments())
                .arg(
                    Arg::new("FILE_TO_QUERY")
                        .required(true)
                        .help("The file to query in the index")
                        .required(true)
                        .value_parser(value_parser!(PathBuf))
                        .action(ArgAction::Append)
                        .num_args(1..),
                ),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::error::ErrorKind;
    use pretty_assertions::assert_eq;

    fn parse_error(arguments: &[&str]) -> ErrorKind {
        build_cli()
            .try_get_matches_from(arguments)
            .expect_err("the arguments are invalid")
            .kind()
    }

    #[test]
    fn test_the_command_definition_is_consistent() {
        build_cli().debug_assert();
    }

    #[test]
    fn test_json_and_binary_conflict() {
        assert_eq!(
            parse_error(&["fbhash", "--json", "--binary", "query", "file"]),
            ErrorKind::ArgumentConflict
        );
    }

    #[test]
    fn test_a_subcommand_is_required() {
        assert_eq!(parse_error(&["fbhash"]), ErrorKind::MissingSubcommand);
    }

    #[test]
    fn test_an_unknown_subcommand_is_rejected() {
        assert_eq!(
            parse_error(&["fbhash", "compare"]),
            ErrorKind::InvalidSubcommand
        );
    }

    #[test]
    fn test_repeated_number_flag_is_rejected() {
        assert_eq!(
            parse_error(&["fbhash", "query", "-n", "2", "-n", "3", "file"]),
            ErrorKind::ArgumentConflict
        );
    }

    #[test]
    fn test_index_requires_a_path() {
        assert_eq!(
            parse_error(&["fbhash", "index"]),
            ErrorKind::MissingRequiredArgument
        );
    }

    #[test]
    fn test_query_defaults() {
        let matches = build_cli()
            .try_get_matches_from(["fbhash", "query", "a", "b"])
            .expect("the arguments are valid");
        let query = matches
            .subcommand_matches("query")
            .expect("query was given");

        assert_eq!(query.get_one::<usize>("RESULT_SIZE"), Some(&5));
        assert_eq!(
            query.get_one::<PathBuf>("state"),
            Some(&PathBuf::from("state.json"))
        );
        assert_eq!(
            query.get_one::<PathBuf>("database"),
            Some(&PathBuf::from("database.json"))
        );
        let files: Vec<&PathBuf> = query
            .get_many::<PathBuf>("FILE_TO_QUERY")
            .expect("files were given")
            .collect();
        assert_eq!(files, [&PathBuf::from("a"), &PathBuf::from("b")]);
    }

    #[test]
    fn test_index_accepts_several_paths_and_global_flags() {
        let matches = build_cli()
            .try_get_matches_from(["fbhash", "--binary", "--quiet", "index", "x", "y"])
            .expect("the arguments are valid");

        assert!(matches.get_flag("binary"));
        assert!(matches.get_flag("quiet"));
        let index = matches
            .subcommand_matches("index")
            .expect("index was given");
        assert_eq!(
            index.get_many::<PathBuf>("INPUT").map(Iterator::count),
            Some(2)
        );
    }
}
