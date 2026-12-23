# crush

A lossless compressor: its own container, an LZ engine, a BWT engine, a chooser
that picks the smaller of the two per block, content-defined deduplication, and
bit-exact recompression of deflate streams inside existing archives.

```
crush [flags] <path>...          compress (default output: <path>.cr)
crush a [flags] <path>...        archive
crush x [flags] <archive.cr>     extract
crush l [flags] <archive.cr>     list what an archive holds
crush t [flags] <archive.cr>     test an archive's integrity
crush info                       show the machine and the engines
crush --version
```

Flags (single letters combine, as in `-pf`):

| flag | meaning |
|---|---|
| `-p, --progress` | progress line: rewritten on a terminal, one line per 5 s otherwise |
| `-f, --force` | overwrite an existing output |
| `-v, --verbose` | statistics |
| `-q, --quiet` | no warnings |
| `-o PATH` | output path |
| `-i PATH` | with `x` and `l`: only this file or folder (repeatable) |
| `-j N` | worker threads (default: every core, capped by memory) |
| `--memory SIZE` | never hold more than this much in flight, e.g. `512M`, `2G` |
| `--block-shift N` | log2 of the average block size (default 21, i.e. 2 MiB) |
| `--engine NAME` | `auto`, `lz`, `bwt`, `store` (default `auto`: smallest wins) |
| `--level N` | effort 1-9 (default 6) |
| `--no-dedup` | do not store repeated blocks once |
| `--` | every path after this is a path, never a flag |

No dependencies beyond the Rust standard library, so it builds offline.

## How it works

```
inputs ─► scan (sorted by extension, then path) ─► content-defined blocks
       ─► per block: LZ or BWT, whichever is smaller ─► container records
       ─► index with file/dir/link tables and block offsets ─► trailer
```

* **Blocks** are cut by a gear rolling hash, average 2 MiB, bounded to 512 KiB
  and 8 MiB. Identical blocks — across files, across directories — are stored
  once and referenced afterwards, so a rebuilt binary or a copied subtree costs
  nothing the second time.
* **LZ engine**: hash-chain match finder with a 3-byte table and four repeat
  distances; greedy parse at levels 1-3, price-driven optimal parse at 4-9; one
  adaptive binary range coder over the token grammar.
* **BWT engine**: suffix array (SA-IS) over the block, move-to-front transform,
  zero-run coding, rANS with per-context frequency tables.
* **Chooser**: `auto` runs the engines on the block and keeps the smaller payload;
  the winner is recorded per block and shown by `crush l -v`.
* **Parallelism**: blocks are compressed by a worker pool and written in block
  order, so the archive is byte-identical at any thread count. The number of
  blocks in flight is bounded by `--memory`.
* **Format**: see [docs/FORMAT.md](docs/FORMAT.md). Per-block CRC-32C, an index
  CRC-32C, a header CRC-32C and a whole-archive CRC-32C in the trailer.

## Measuring

`bench/measure.py` runs a tool, reports wall clock and the peak RSS of that
child (via `wait4`), medians over N runs, and prints the command.

```
python3 bench/measure.py --runs 5 --file <corpus> --crush ./target/release/crush \
    --nzip <path>/nzip --threads 1 --level 6
```

`bench/corpora.sh` fetches the public corpora (Silesia ~212 MB, enwik8 ~100 MB)
and builds the local ones; it is idempotent and prints what it made.
