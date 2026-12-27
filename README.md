# crush

A lossless compressor, written in tandem: its own container, an LZ engine, a
BWT engine, a per-block chooser, and a command line. The roadmap (deflate
recompression, rANS literals) is on `ref/rust-reference`, which holds the Rust
implementation the port started from — a reference to port from, never an
alternative build. That branch does not build as committed; the tandem BWT
stream is pinned against an independent Python port instead (see
[docs/FORMAT.md](docs/FORMAT.md#bwt-payload)).

Version 0.1.0.

## Build and run

```sh
make            # tandem build src/main.tdm -o bin/crush
make test       # the CLI round trip, the library test, the rANS self test and the BWT engine test
```

```
crush a <file> [-o out.cr]       archive (default output: <file>.cr)
crush x <archive.cr> [-o dir]    extract
crush l [-v] <archive.cr>        list what an archive holds (-v: each block's engine)
crush t <archive.cr>             test an archive's integrity
```

## Use it as a library

`src/crush.tdm` is the package entry (`package.tdm` names it), so a project
that resolves the loki catalog entry can import it by name:

```tandem
import { compress, extract, list, verify } from "crush";
```

| call | answers |
|---|---|
| `compress(data: number[], name: string): number[]` | a `.cr` archive holding one file called `name` |
| `extract(blob: number[]): Entry[]` | `{ path, data }` for every file, checksums and sizes verified |
| `list(blob: number[]): FileInfo[]` | `{ path, size }` for every file, without decoding a block |
| `verify(blob: number[]): boolean` | decodes every block and checks its CRC; throws on a damaged archive |
| `blocks(blob: number[]): BlockInfo[]` | `{ kind, rawSize, encSize, target }` for every block record, in file order |
| `kindName(kind: number): string` | the engine name for a block kind: `store`, `lz`, `bwt`, `dup` |

`src/main.tdm` is the command line and only wraps those.

## What works today

* `.cr` container v1: header, self-describing block records with CRC-32C, an
  index at the end, and a trailer carrying the index offset, its CRC, and the
  whole-archive length and CRC. Spec: [docs/FORMAT.md](docs/FORMAT.md).
* LZ engine: hash-chain match finder, four repeat distances, an adaptive binary
  range coder over the token grammar the Rust oracle also uses.
* BWT engine (`src/bwt.tdm`): suffix sort by prefix doubling, move-to-front,
  zero-run coding in bijective base 2, and a four-context rANS coder. The
  stream layout is in [docs/FORMAT.md](docs/FORMAT.md#bwt-payload).
* Per-block chooser: each block is coded with both LZ and BWT and the smaller
  payload is kept; a block that does not shrink is stored. `crush l -v` shows
  the engine and sizes of every block.
* Fixed-size 256 KiB blocks; identical blocks (same CRC and length) are stored
  once and referenced.

## What is not there yet

* Deflate recompression (`crush z`): only in the Rust reference.
* Content-defined block cuts: the tandem build cuts at a fixed 256 KiB.
* Multiple files and directories in one archive, symlinks, modes and times:
  one file per archive for now.

## Measured

1 MiB of `/usr/share/doc` text (the first 1,048,576 bytes of the corpus
`bench/corpora.sh` builds), single-threaded, machine load ~44 so timings are
inflated:

| build | archive | ratio | compress |
|---|---|---|---|
| tandem, LZ + BWT chooser | 190,626 | 5.50x | 14.6 s (0.072 MB/s) |

All four 256 KiB blocks chose BWT. A 1.33 MB corpus from the same tree gave
259,896 bytes (5.13x) in 25.4 s: five blocks BWT, the last 22.5 KB block LZ.
`bench/engines.sh <file>` prints the same per-block table for any file.

Historical rows, before the BWT engine and while the reference branch still
built: LZ alone gave 217,666 bytes (4.82x) in 1.62 s on the same recipe, and
the Rust oracle at level 1 gave 178,137 bytes (5.89x) in 0.050 s. The ratio
moved toward the oracle; the time is dominated by the suffix sort, which is
the next thing to speed up.
