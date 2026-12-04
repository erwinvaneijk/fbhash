ChangeLog
=========

Version 0.2.0
-------------

Indexes from earlier versions must be rebuilt: scores and the binary format changed.

Chunk weights now follow the FbHash paper: `(1 + log10 f) * log10(N / df)`, with N
the number of indexed documents and df the number of documents containing the chunk.
Weights are no longer negative. Every similarity score changes, and state and
database files from earlier versions give wrong scores: re-index.

Indexing writes its output buffered again, which makes it much faster.

The `--binary` format is now [postcard](https://docs.rs/postcard) instead of the
unmaintained bincode. Binary state and database files from earlier versions no longer
load: re-index. A corrupt binary file can no longer make fbhash allocate more memory
than the file's size.

Bad input gives an error that names the file instead of a panic. Unreadable files are
skipped during indexing with a warning. `-n` may be given only once, and `--version`
reports the crate version.

Version 0.1.6
-------------

Relicensed to EUPL-1.2

Version 0.1.4
-------------

Updated the dependencies to no longer use the vulnerable version of
zerocopy.

Version 0.1.3
-------------

Updated all the dependencies.
Updated the copyright notice.
Bumped the version number.
