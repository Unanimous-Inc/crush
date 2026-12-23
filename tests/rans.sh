#!/bin/sh
# Standalone rANS round trip: build src/rans.tdm with a driver and require every
# literal sequence to come back byte for byte.
set -eu
TANDEM=${TANDEM:-tandem}
T=$(mktemp -d)
trap 'rm -rf "$T"' EXIT
cat src/rans.tdm > "$T/driver.tdm"
cat >> "$T/driver.tdm" <<'TDM'
fn main(): void {
  const lits: number[] = [];
  let x: number = 12345;
  for (let i: number = 0; i < 20000; i++) {
    x = (x * 1103515245 + 12345) % 2147483648;
    lits.push(Math.floor(x / 65536) % 97);
  }
  println("rans self test: " + String(ransSelfTest(lits)));
  println("one: " + String(ransSelfTest([7])));
  println("two: " + String(ransSelfTest([1, 2])));
  if (!ransSelfTest(lits)) { throw new Error("rANS round trip failed"); }
}
main();
TDM
"$TANDEM" build "$T/driver.tdm" -o "$T/rans"
"$T/rans"
