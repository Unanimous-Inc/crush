#!/usr/bin/env python3
"""Time and size harness: runs one tool at a time, reports wall clock and the peak
RSS of *that child* (from wait4), medians over N runs, and prints the exact
command so a number can be reproduced.

Every timing in the crush benchmark report comes from this file.
"""

import argparse
import os
import statistics
import sys
import time


def run_measured(cmd):
    """One run: wall clock, peak RSS in bytes, exit status. Output is discarded."""
    t0 = time.monotonic()
    pid = os.fork()
    if pid == 0:
        try:
            devnull = os.open(os.devnull, os.O_WRONLY)
            os.dup2(devnull, 1)
            os.dup2(devnull, 2)
            os.execvp(cmd[0], cmd)
        finally:
            os._exit(127)
    _, status, ru = os.wait4(pid, 0)
    return time.monotonic() - t0, ru.ru_maxrss * 1024, os.waitstatus_to_exitcode(status)


def mb_per_s(nbytes, seconds):
    return (nbytes / 1e6) / seconds if seconds > 0 else 0.0


def rm(path):
    if os.path.isdir(path):
        os.system(f"rm -rf {path!r}")
    elif os.path.exists(path):
        os.remove(path)


def bench(name, exe, path, size, threads, level, runs, tmp):
    if name == "crush":
        arc = tmp + ".cr"
        ccmd = [exe, "a", "-f", "-q", "--level", level, "-j", threads, "-o", arc, path]
        dcmd = [exe, "x", "-f", "-q", "-o", tmp + ".dir", arc]
    else:
        arc = tmp + ".nz"
        ccmd = [exe, "a", "-f", "-q", "-T", threads, path, arc]
        dcmd = [exe, "x", "-f", "-q", arc, tmp + ".nz.dir"]
    ctimes, crss, dtimes = [], [], []
    for _ in range(runs):
        rm(arc)
        el, rss, code = run_measured(ccmd)
        if code != 0:
            print(f"  {name}: compress exited {code}")
            return
        ctimes.append(el)
        crss.append(rss)
        rm(tmp + ".dir")
        rm(tmp + ".nz.dir")
        el, rss, code = run_measured(dcmd)
        if code != 0:
            print(f"  {name}: decompress exited {code}")
            return
        dtimes.append(el)
    csize = os.path.getsize(arc)
    c = statistics.median(ctimes)
    d = statistics.median(dtimes)
    print(
        f"  {name:<10} {c:8.3f} {mb_per_s(size, c):10.1f} {size/csize:8.3f} "
        f"{d:8.3f} {mb_per_s(size, d):10.1f} {max(crss)/1e6:10.1f}  {csize}",
        flush=True,
    )
    rm(arc)
    rm(tmp + ".dir")
    rm(tmp + ".nz.dir")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--runs", type=int, default=5)
    ap.add_argument("--file", required=True)
    ap.add_argument("--crush", default="./target/release/crush")
    ap.add_argument("--nzip", default="")
    ap.add_argument("--threads", default="1")
    ap.add_argument("--level", default="6")
    args = ap.parse_args()
    size = os.path.getsize(args.file)
    tmp = f"/tmp/crush-bench-{os.getpid()}"
    print(f"# {args.file}  {size/1e6:.1f} MB  threads={args.threads}  level={args.level}")
    print("# tool          comp_s  comp_MB/s    ratio    dec_s  dec_MB/s  peakRSS_MB  out_bytes")
    for name, exe in (("crush", args.crush), ("nzip", args.nzip)):
        if exe:
            bench(name, exe, args.file, size, args.threads, args.level, args.runs, tmp)


if __name__ == "__main__":
    sys.exit(main())
