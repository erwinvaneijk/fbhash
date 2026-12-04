ChangeLog
=========

Unreleased
----------

Chunk weights now follow the FbHash paper: `(1 + log10 f) * log10(N / df)`, with N
the number of indexed documents and df the number of documents containing the chunk.
Weights are no longer negative. Every similarity score changes, and state and
database files from earlier versions give wrong scores: re-index.

Indexing writes its output buffered again, which makes it much faster.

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
