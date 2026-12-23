//! Command line: `crush a|x|l|t|info`, combined single-letter flags, `--`
//! terminator, and values either attached (`-j2`) or following (`-j 2`).

use std::path::PathBuf;

use crate::container::{self, Options};
use crate::engine::Engine;
use crate::progress::human;
use crate::sys;

#[derive(Debug)]
pub struct Fail {
    pub msg: String,
    pub code: i32,
}

impl Fail {
    fn new(msg: impl Into<String>) -> Fail {
        Fail { msg: msg.into(), code: 1 }
    }
    fn code(msg: impl Into<String>, code: i32) -> Fail {
        Fail { msg: msg.into(), code }
    }
}

type R<T> = Result<T, Fail>;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

const USAGE: &str = "\
crush - a lossless compressor

  crush [flags] <path>...          compress (default output: <path>.cr)
  crush a [flags] <path>...        archive
  crush x [flags] <archive.cr>     extract
  crush l [flags] <archive.cr>     list what an archive holds
  crush t [flags] <archive.cr>     test an archive's integrity
  crush info                       show the machine and the engines
  crush --version

Flags (single letters combine, as in -pf):
  -p, --progress      progress line; rewritten on a terminal, one line per 5s otherwise
  -f, --force         overwrite an existing output
  -v, --verbose       per-archive statistics
  -q, --quiet         no warnings
  -o PATH             output path
  -i PATH             with x and l: only this file or folder (repeatable)
  -j N                worker threads (default: every core, capped by memory)
  --memory SIZE       never use more than this much memory, e.g. 512M, 2G
  --block-shift N     log2 of the average block size (default 21, i.e. 2 MiB)
  --engine NAME       auto, lz, bwt or store (default auto: the smallest wins)
  --level N           effort 1-9 (default 6)
  --no-dedup          do not store repeated blocks once
  --follow            follow symbolic links instead of storing them
  --                  every path after this is a path, never a flag
";

struct Parsed {
    command: Option<char>,
    paths: Vec<PathBuf>,
    include: Vec<String>,
    out: Option<PathBuf>,
    opts: Options,
    verbose: bool,
    quiet: bool,
    threads_given: bool,
}

fn parse_value(flag: char) -> bool {
    matches!(flag, 'o' | 'i' | 'j' | 'T')
}

fn long_takes_value(name: &str) -> bool {
    matches!(name, "memory" | "block-shift" | "engine" | "level" | "out" | "include")
}

fn parse(argv: &[String]) -> R<Parsed> {
    let mut p = Parsed {
        command: None,
        paths: Vec::new(),
        include: Vec::new(),
        out: None,
        opts: Options::default(),
        verbose: false,
        quiet: false,
        threads_given: false,
    };
    let mut i = 0usize;
    let mut only_paths = false;
    let mut saw_any = false;

    while i < argv.len() {
        let a = &argv[i];
        i += 1;
        if only_paths {
            p.paths.push(PathBuf::from(a));
            continue;
        }
        if a == "--" {
            only_paths = true;
            continue;
        }
        if let Some(rest) = a.strip_prefix("--") {
            let (name, inline) = match rest.split_once('=') {
                Some((n, v)) => (n, Some(v.to_string())),
                None => (rest, None),
            };
            if !long_takes_value(name) && inline.is_some() {
                return Err(Fail::new(format!("--{name} takes no value")));
            }
            let value = |p: &mut Parsed, i: &mut usize| -> R<String> {
                if let Some(v) = inline.clone() {
                    return Ok(v);
                }
                let v = argv
                    .get(*i)
                    .cloned()
                    .ok_or_else(|| Fail::new(format!("--{name} needs a value")))?;
                *i += 1;
                let _ = p;
                Ok(v)
            };
            match name {
                "progress" => p.opts.progress = true,
                "force" => p.opts.force = true,
                "verbose" => p.verbose = true,
                "quiet" => p.quiet = true,
                "no-dedup" => p.opts.dedup = false,
                "follow" => p.opts.follow = true,
                "help" => {
                    print!("{USAGE}");
                    std::process::exit(0);
                }
                "version" => {
                    println!("crush {VERSION}");
                    std::process::exit(0);
                }
                "memory" => {
                    let v = value(&mut p, &mut i)?;
                    p.opts.memory = sys::parse_size(&v);
                    if p.opts.memory == 0 {
                        return Err(Fail::new(format!("--memory: cannot read {v}")));
                    }
                }
                "block-shift" => {
                    let v = value(&mut p, &mut i)?;
                    p.opts.block_shift = v
                        .parse()
                        .map_err(|_| Fail::new(format!("--block-shift: cannot read {v}")))?;
                    if !(16..=28).contains(&p.opts.block_shift) {
                        return Err(Fail::new("--block-shift must be 16 to 28"));
                    }
                }
                "engine" => {
                    let v = value(&mut p, &mut i)?;
                    p.opts.engine = Engine::parse(&v)
                        .ok_or_else(|| Fail::new(format!("--engine: unknown engine {v}")))?;
                }
                "level" => {
                    let v = value(&mut p, &mut i)?;
                    p.opts.level = v
                        .parse()
                        .map_err(|_| Fail::new(format!("--level: cannot read {v}")))?;
                    if !(1..=9).contains(&p.opts.level) {
                        return Err(Fail::new("--level must be 1 to 9"));
                    }
                }
                "out" => p.out = Some(PathBuf::from(value(&mut p, &mut i)?)),
                "include" => {
                    let v = value(&mut p, &mut i)?;
                    p.include.push(v);
                }
                _ => return Err(Fail::new(format!("unknown flag --{name}"))),
            }
            continue;
        }
        if a.len() > 1 && a.starts_with('-') {
            let chars: Vec<char> = a.chars().skip(1).collect();
            let mut k = 0usize;
            while k < chars.len() {
                let c = chars[k];
                k += 1;
                if c == 'h' {
                    print!("{USAGE}");
                    std::process::exit(0);
                }
                if parse_value(c) {
                    let rest: String = chars[k..].iter().collect();
                    let v = if !rest.is_empty() {
                        rest
                    } else {
                        let v = argv
                            .get(i)
                            .cloned()
                            .ok_or_else(|| Fail::new(format!("-{c} needs a value")))?;
                        i += 1;
                        v
                    };
                    match c {
                        'o' => p.out = Some(PathBuf::from(v)),
                        'i' => p.include.push(v),
                        'j' | 'T' => {
                            p.opts.threads = v
                                .parse()
                                .map_err(|_| Fail::new(format!("-{c}: cannot read {v}")))?;
                            if p.opts.threads == 0 {
                                return Err(Fail::new("-j needs at least 1"));
                            }
                            p.threads_given = true;
                        }
                        _ => unreachable!(),
                    }
                    break;
                }
                match c {
                    'p' => p.opts.progress = true,
                    'f' => p.opts.force = true,
                    'v' => p.verbose = true,
                    'q' => p.quiet = true,
                    _ => return Err(Fail::new(format!("unknown flag -{c}"))),
                }
            }
            continue;
        }
        if !saw_any && p.command.is_none() {
            if a.len() == 1 {
                let c = a.chars().next().unwrap();
                if matches!(c, 'a' | 'x' | 'l' | 't') {
                    p.command = Some(c);
                    saw_any = true;
                    continue;
                }
            }
        }
        saw_any = true;
        p.paths.push(PathBuf::from(a));
    }
    Ok(p)
}

pub fn run(argv: &[String]) -> R<()> {
    if argv.is_empty() {
        print!("{USAGE}");
        return Ok(());
    }
    let p = parse(argv)?;

    // With no command, decide from what the path is: an archive is listed, and
    // anything else is compressed.
    let command = match p.command {
        Some(c) => c,
        None => {
            let first = p.paths.first().ok_or_else(|| Fail::new("no input given (try --help)"))?;
            if container::is_archive(first) {
                'l'
            } else {
                'a'
            }
        }
    };

    let mut opts = p.opts.clone();
    if !p.threads_given {
        let cpus = sys::cpus();
        let budget = if opts.memory > 0 { opts.memory } else { sys::memory_budget() };
        let per_worker = (1u64 << opts.block_shift) * 6;
        let by_mem = (budget * 3 / 4 / per_worker).max(1) as usize;
        opts.threads = cpus.min(by_mem).max(1);
    }

    match command {
        'a' => {
            if p.paths.is_empty() {
                return Err(Fail::new("a: no input given"));
            }
            if p.out.is_some() && p.paths.len() > 1 {
                return Err(Fail::new("-o names one archive, but several inputs were given"));
            }
            let st = container::create(&p.paths, p.out.as_deref(), &opts)
                .map_err(|e| Fail::new(e.to_string()))?;
            if p.verbose || !p.quiet {
                let ratio = if st.bytes_in > 0 {
                    st.bytes_in as f64 / st.bytes_out as f64
                } else {
                    0.0
                };
                eprintln!(
                    "crush: {} files, {} blocks ({} deduplicated), {} -> {} ({ratio:.2}x) in {:.2}s",
                    st.files,
                    st.blocks,
                    st.dup_blocks,
                    human(st.bytes_in),
                    human(st.bytes_out),
                    st.elapsed
                );
            }
            if !p.quiet && !warn_skipped(&p.paths, opts.follow) {
                return Err(Fail::code("some paths were left out", 2));
            }
            Ok(())
        }
        'x' => {
            let archive = p.paths.first().ok_or_else(|| Fail::new("x: no archive given"))?;
            if p.paths.len() > 2 {
                return Err(Fail::new("x takes one archive and at most one output directory"));
            }
            let out = p.out.clone().or_else(|| p.paths.get(1).cloned());
            let st = container::extract(archive, out.as_deref(), &p.include, &opts)
                .map_err(|e| Fail::new(format!("{}: {e}", archive.display())))?;
            if p.verbose {
                eprintln!(
                    "crush: {} files, {} written in {:.2}s",
                    st.files,
                    human(st.bytes_out),
                    st.elapsed
                );
            }
            Ok(())
        }
        'l' => {
            let archive = p.paths.first().ok_or_else(|| Fail::new("l: no archive given"))?;
            container::list(archive, &p.include, p.verbose)
                .map_err(|e| Fail::new(format!("{}: {e}", archive.display())))?;
            Ok(())
        }
        't' => {
            let archive = p.paths.first().ok_or_else(|| Fail::new("t: no archive given"))?;
            let st = container::test(archive, &opts)
                .map_err(|e| Fail::new(format!("{}: {e}", archive.display())))?;
            eprintln!(
                "crush: {} ok, {} files, {} blocks in {:.2}s",
                archive.display(),
                st.files,
                st.blocks,
                st.elapsed
            );
            Ok(())
        }
        _ => Err(Fail::new(format!("unknown command {command}"))),
    }
}

fn warn_skipped(paths: &[PathBuf], follow: bool) -> bool {
    let Ok(source) = crate::walk::scan(paths, follow) else {
        return true;
    };
    if source.skipped.is_empty() {
        return true;
    }
    for (p, why) in source.skipped.iter().take(20) {
        eprintln!("crush: left out {} ({why})", p.display());
    }
    if source.skipped.len() > 20 {
        eprintln!("crush: and {} more left out", source.skipped.len() - 20);
    }
    false
}

pub fn info() -> R<()> {
    println!("crush {VERSION}");
    println!("cpu        {}", sys::cpu_model());
    println!("cores      {}", sys::cpus());
    println!("memory     {} usable now", human(sys::memory_budget()));
    let l2 = sys::cache_bytes("2");
    let l3 = sys::cache_bytes("3");
    if l2 > 0 {
        println!("l2 cache   {}", human(l2));
    }
    if l3 > 0 {
        println!("l3 cache   {}", human(l3));
    }
    println!("engines    store, lz, bwt (chosen per block by size)");
    println!("format     crush container v1, crc-32c per block and over the whole archive");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(s: &[&str]) -> Vec<String> {
        s.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn combined_short_flags() {
        let p = parse(&args(&["a", "-pf", "x"])).unwrap();
        assert!(p.opts.progress && p.opts.force);
        assert_eq!(p.command, Some('a'));
        assert_eq!(p.paths, vec![PathBuf::from("x")]);
    }

    #[test]
    fn value_flags_attached_and_separate() {
        let p = parse(&args(&["a", "-j4", "-o", "out.cr", "in"])).unwrap();
        assert_eq!(p.opts.threads, 4);
        assert_eq!(p.out.as_deref(), Some(std::path::Path::new("out.cr")));
        let p = parse(&args(&["a", "-ofoo.cr", "in"])).unwrap();
        assert_eq!(p.out.as_deref(), Some(std::path::Path::new("foo.cr")));
    }

    #[test]
    fn double_dash_terminates_flags() {
        let p = parse(&args(&["a", "--", "-weird-name"])).unwrap();
        assert_eq!(p.paths, vec![PathBuf::from("-weird-name")]);
    }

    #[test]
    fn long_flags_with_equals() {
        let p = parse(&args(&["a", "--memory=1G", "--engine=lz", "in"])).unwrap();
        assert_eq!(p.opts.memory, 1 << 30);
        assert_eq!(p.opts.engine, Engine::Lz);
    }

    #[test]
    fn unknown_flag_is_an_error() {
        assert!(parse(&args(&["a", "-z"]))
            .err()
            .map(|e| e.msg.contains("unknown flag"))
            .unwrap_or(false));
    }

    #[test]
    fn repeated_include() {
        let p = parse(&args(&["x", "a.cr", "-i", "one", "-i", "two"])).unwrap();
        assert_eq!(p.include, vec!["one".to_string(), "two".to_string()]);
    }
}
