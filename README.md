# crush

A lossless compressor, written in tandem: its own container, an LZ engine, and
a command line. The roadmap (BWT engine, per-block chooser, deflate
recompression, rANS literals) is on `ref/rust-reference`, which holds the Rust
implementation that proved the format — a reference to port from and an oracle
for byte-for-byte comparisons, never an alternative build.

Version 0.1.0.

## Build and run

```sh
make            # tandem build src/crush.tdm -o bin/crush
make test       # archive, test and extract a 300 KB file and compare the bytes
```

```
crush a <file> [-o out.cr]       archive (default output: <file>.cr)
crush x <archive.cr> [-o dir]    extract
crush l <archive.cr>             list what an archive holds
crush t <archive.cr>             test an archive's integrity
```

## What works today

* `.cr` container v1: header, self-describing block records with CRC-32C, an
  index at the end, and a trailer carrying the index offset, its CRC, and the
  whole-archive length and CRC. Spec: [docs/FORMAT.md](docs/FORMAT.md).
* LZ engine: hash-chain match finder, four repeat distances, an adaptive binary
  range coder over the token grammar the Rust oracle also uses.
* Fixed-size 256 KiB blocks; identical blocks (same CRC and length) are stored
  once and referenced.

## What is not there yet

* BWT engine and the per-block chooser.
* Deflate recompression (`crush z`): only in the Rust reference.
* Content-defined block cuts: the tandem build cuts at a fixed 256 KiB.
* Multiple files and directories in one archive, symlinks, modes and times:
  one file per archive for now.

## Measured beside the oracle

1 MiB of `/usr/share/doc` text, single-threaded, machine load ~25 so timings
are inflated:

| build | archive | ratio | compress |
|---|---|---|---|
| tandem | 217,666 | 4.82x | 1.62 s (0.65 MB/s) |
| Rust oracle, level 1 | 178,137 | 5.89x | 0.050 s (21 MB/s) |

The gap is the point of the exercise: per-call cost in the coder, not the parse.
