# crush

A lossless compressor for tandem: its own container, an LZ engine, a BWT engine,
a per-block chooser, content-defined deduplication, and bit-exact recompression
of deflate streams inside existing zip and gzip archives.

**Status: port in progress.** The package is being written in tandem. The Rust
implementation that proved the format and measured the engines is kept, unshipped,
on the branch `ref/rust-reference` — a reference to port from and a byte-for-byte
oracle for comparisons, not an alternative build.

The format is documented in `docs/FORMAT.md` and is language-neutral.
