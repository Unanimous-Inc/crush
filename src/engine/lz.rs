//! The LZ engine: a hash-chain match finder, a price-driven optimal parse, and a
//! binary range coder whose probabilities adapt as the block goes.
//!
//! The coded stream is a sequence of tokens, each either a literal or a match
//! (length, distance). Four repeat distances are kept, so a match that reuses the
//! distance of a recent match costs a couple of bits instead of a distance code.
//!
//! Grammar, all bits through one range coder:
//!
//! ```text
//! token      is_match[state][pos & 3]
//!   literal  literal[ctx]                        ctx = previous byte's high 4 bits
//!    match   is_rep[state]
//!              rep:   is_rep_g0 / is_rep_g1 / is_rep_g2  (which of four distances)
//!                     rep_len[state]               length - 2
//!            new:     len[state][pos & 3]           length - 2
//!                     pos_slot[len_state] + footer bits (reverse tree or direct)
//! ```

use std::io;

const PROB_BITS: u32 = 11;
const PROB_TOTAL: u32 = 1 << PROB_BITS;
const MOVE_BITS: u32 = 5;

const NUM_STATES: usize = 12;
const POS_STATES: usize = 4;
const LIT_CTX: usize = 16;
const MIN_MATCH: usize = 3;
const MAX_MATCH: usize = 273;

// ---------------------------------------------------------------- range coder

struct Encoder {
    low: u64,
    range: u32,
    cache: u8,
    cache_size: u64,
    out: Vec<u8>,
}

impl Encoder {
    fn new(cap: usize) -> Encoder {
        Encoder { low: 0, range: 0xFFFF_FFFF, cache: 0, cache_size: 1, out: Vec::with_capacity(cap) }
    }

    #[inline]
    fn bit(&mut self, p: &mut u16, bit: u32) {
        let bound = (self.range >> PROB_BITS) * (*p as u32);
        if bit == 0 {
            self.range = bound;
            *p += ((PROB_TOTAL as u16) - *p) >> MOVE_BITS;
        } else {
            self.low += bound as u64;
            self.range -= bound;
            *p -= *p >> MOVE_BITS;
        }
        while self.range < (1 << 24) {
            self.range <<= 8;
            self.shift_low();
        }
    }

    #[inline]
    fn direct(&mut self, value: u32, nbits: u32) {
        for i in (0..nbits).rev() {
            self.range >>= 1;
            if (value >> i) & 1 == 1 {
                self.low += self.range as u64;
            }
            while self.range < (1 << 24) {
                self.range <<= 8;
                self.shift_low();
            }
        }
    }

    fn shift_low(&mut self) {
        if (self.low as u32) < 0xFF00_0000u32 || (self.low >> 32) != 0 {
            let carry = (self.low >> 32) as u8;
            let mut temp = self.cache;
            loop {
                self.out.push(temp.wrapping_add(carry));
                temp = 0xFF;
                self.cache_size -= 1;
                if self.cache_size == 0 {
                    break;
                }
            }
            self.cache = ((self.low >> 24) & 0xFF) as u8;
        }
        self.cache_size += 1;
        // The shift is a 32-bit one, so the top bits leave the window here
        // rather than being carried into the next byte.
        self.low = ((self.low as u32) << 8) as u64;
    }

    fn finish(mut self) -> Vec<u8> {
        for _ in 0..5 {
            self.shift_low();
        }
        self.out
    }
}

struct Decoder<'a> {
    code: u32,
    range: u32,
    buf: &'a [u8],
    pos: usize,
}

impl<'a> Decoder<'a> {
    fn new(buf: &'a [u8]) -> io::Result<Decoder<'a>> {
        if buf.len() < 5 {
            return Err(err("truncated LZ stream"));
        }
        let mut code = 0u32;
        for &b in &buf[..5] {
            code = (code << 8) | b as u32;
        }
        Ok(Decoder { code, range: 0xFFFF_FFFF, buf, pos: 5 })
    }

    #[inline]
    fn next_byte(&mut self) -> u8 {
        let b = self.buf.get(self.pos).copied().unwrap_or(0);
        self.pos += 1;
        b
    }

    #[inline]
    fn bit(&mut self, p: &mut u16) -> u32 {
        let bound = (self.range >> PROB_BITS) * (*p as u32);
        let bit;
        if self.code < bound {
            self.range = bound;
            *p += ((PROB_TOTAL as u16) - *p) >> MOVE_BITS;
            bit = 0;
        } else {
            self.code -= bound;
            self.range -= bound;
            *p -= *p >> MOVE_BITS;
            bit = 1;
        }
        while self.range < (1 << 24) {
            self.range <<= 8;
            self.code = (self.code << 8) | self.next_byte() as u32;
        }
        bit
    }

    #[inline]
    fn direct(&mut self, nbits: u32) -> u32 {
        let mut v = 0u32;
        for _ in 0..nbits {
            self.range >>= 1;
            let bit = if self.code >= self.range {
                self.code -= self.range;
                1
            } else {
                0
            };
            v = (v << 1) | bit;
            while self.range < (1 << 24) {
                self.range <<= 8;
                self.code = (self.code << 8) | self.next_byte() as u32;
            }
        }
        v
    }
}

fn err(msg: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, msg.to_string())
}

// ------------------------------------------------------------------- models

struct LenModel {
    choice: u16,
    choice2: u16,
    low: Vec<u16>,
    mid: Vec<u16>,
    high: Vec<u16>,
}

impl LenModel {
    fn new(pos_states: usize) -> LenModel {
        LenModel {
            choice: PROB_TOTAL as u16 / 2,
            choice2: PROB_TOTAL as u16 / 2,
            low: vec![PROB_TOTAL as u16 / 2; pos_states * 8],
            mid: vec![PROB_TOTAL as u16 / 2; pos_states * 8],
            high: vec![PROB_TOTAL as u16 / 2; 256],
        }
    }

    fn encode(&mut self, rc: &mut Encoder, len: usize, pos_state: usize) {
        let mut len = len - 2;
        if len < 8 {
            rc.bit(&mut self.choice, 0);
            enc_tree(&mut self.low[pos_state * 8..pos_state * 8 + 8], rc, len as u32, 3);
            return;
        }
        rc.bit(&mut self.choice, 1);
        len -= 8;
        if len < 8 {
            rc.bit(&mut self.choice2, 0);
            enc_tree(&mut self.mid[pos_state * 8..pos_state * 8 + 8], rc, len as u32, 3);
            return;
        }
        rc.bit(&mut self.choice2, 1);
        len -= 8;
        enc_tree(&mut self.high, rc, len as u32, 8);
    }

    fn decode(&mut self, rc: &mut Decoder, pos_state: usize) -> io::Result<usize> {
        if rc.bit(&mut self.choice) == 0 {
            return Ok(2 + dec_tree(&mut self.low[pos_state * 8..pos_state * 8 + 8], rc, 3)? as usize);
        }
        if rc.bit(&mut self.choice2) == 0 {
            return Ok(10 + dec_tree(&mut self.mid[pos_state * 8..pos_state * 8 + 8], rc, 3)? as usize);
        }
        Ok(18 + dec_tree(&mut self.high, rc, 8)? as usize)
    }
}

fn enc_tree(probs: &mut [u16], rc: &mut Encoder, symbol: u32, nbits: u32) {
    let mut m = 1u32;
    for i in (0..nbits).rev() {
        let bit = (symbol >> i) & 1;
        rc.bit(&mut probs[m as usize], bit);
        m = (m << 1) | bit;
    }
}

fn dec_tree(probs: &mut [u16], rc: &mut Decoder, nbits: u32) -> io::Result<u32> {
    if probs.len() < (1 << nbits) {
        return Err(err("bit tree out of room"));
    }
    let mut m = 1u32;
    for _ in 0..nbits {
        let bit = rc.bit(&mut probs[m as usize]);
        m = (m << 1) | bit;
    }
    Ok(m - (1 << nbits))
}

/// A reverse bit tree, used for the low distance bits exactly as LZMA does: the
/// bits go in from the bottom, which keeps the low bits of a distance adjacent
/// in the probability array and therefore cheap.
fn enc_rev_tree(probs: &mut [u16], rc: &mut Encoder, symbol: u32, nbits: u32) {
    let mut m = 1u32;
    for i in 0..nbits {
        let bit = (symbol >> i) & 1;
        rc.bit(&mut probs[m as usize], bit);
        m = (m << 1) | bit;
    }
}

fn dec_rev_tree(probs: &mut [u16], rc: &mut Decoder, nbits: u32) -> u32 {
    let mut m = 1u32;
    let mut symbol = 0u32;
    for i in 0..nbits {
        let bit = rc.bit(&mut probs[m as usize]);
        m = (m << 1) | bit;
        symbol |= bit << i;
    }
    symbol
}

const END_POS: u32 = 14;
const ALIGN_BITS: u32 = 4;
const ALIGN_SIZE: usize = 1 << ALIGN_BITS;
const START_POS: usize = 4;

struct Models {
    is_match: Vec<u16>,
    is_rep: [u16; NUM_STATES],
    is_rep_g0: [u16; NUM_STATES],
    is_rep_g1: [u16; NUM_STATES],
    is_rep_g2: [u16; NUM_STATES],
    len: LenModel,
    rep_len: LenModel,
    lit: Vec<u16>,
    pos_slot: Vec<u16>,
    spec_pos: Vec<u16>,
    align: Vec<u16>,
}

impl Models {
    fn new() -> Models {
        let half = PROB_TOTAL as u16 / 2;
        Models {
            is_match: vec![half; NUM_STATES * POS_STATES],
            is_rep: [half; NUM_STATES],
            is_rep_g0: [half; NUM_STATES],
            is_rep_g1: [half; NUM_STATES],
            is_rep_g2: [half; NUM_STATES],
            len: LenModel::new(POS_STATES * 16),
            rep_len: LenModel::new(16),
            lit: vec![half; LIT_CTX * 0x100],
            pos_slot: vec![half; 4 * 64],
            spec_pos: vec![half; 128],
            align: vec![half; ALIGN_SIZE],
        }
    }
}

#[inline]
fn state_lit(s: usize) -> usize {
    if s < 4 {
        0
    } else if s < 10 {
        s - 3
    } else {
        s - 6
    }
}

#[inline]
fn state_match(s: usize) -> usize {
    if s < 7 { 7 } else { 10 }
}

#[inline]
fn state_rep(s: usize) -> usize {
    if s < 7 { 8 } else { 11 }
}

#[inline]
fn lit_ctx(data: &[u8], p: usize) -> usize {
    if p == 0 {
        0
    } else {
        (data[p - 1] >> 4) as usize
    }
}

#[inline]
fn pos_slot_of(dist: u32) -> u32 {
    if dist < 4 {
        return dist;
    }
    let n = 31 - dist.leading_zeros();
    (n << 1) | ((dist >> (n - 1)) & 1)
}

#[inline]
fn len_to_pos_state(len: usize) -> usize {
    if len - 2 < POS_STATES { len - 2 } else { POS_STATES - 1 }
}

fn encode_dist(rc: &mut Encoder, m: &mut Models, dist: u32, len: usize) {
    let slot = pos_slot_of(dist);
    let ls = len_to_pos_state(len);
    enc_tree(&mut m.pos_slot[ls * 64..ls * 64 + 64], rc, slot, 6);
    if slot < 4 {
        return;
    }
    let footer = (slot >> 1) - 1;
    let base = (2 | (slot & 1)) << footer;
    let reduced = dist - base;
    if slot < END_POS {
        let start = (base - slot) as usize;
        enc_rev_tree(&mut m.spec_pos[start..], rc, reduced, footer);
    } else {
        rc.direct(reduced >> ALIGN_BITS, footer - ALIGN_BITS);
        enc_rev_tree(&mut m.align, rc, reduced & (ALIGN_SIZE as u32 - 1), ALIGN_BITS);
    }
}

fn decode_dist(rc: &mut Decoder, m: &mut Models, len: usize) -> io::Result<u32> {
    let ls = len_to_pos_state(len);
    let slot = dec_tree(&mut m.pos_slot[ls * 64..ls * 64 + 64], rc, 6)?;
    if slot < 4 {
        return Ok(slot);
    }
    let footer = (slot >> 1) - 1;
    let base = (2 | (slot & 1)) << footer;
    let reduced = if slot < END_POS {
        let start = (base - slot) as usize;
        dec_rev_tree(&mut m.spec_pos[start..], rc, footer)
    } else {
        let high = rc.direct(footer - ALIGN_BITS);
        let low = dec_rev_tree(&mut m.align, rc, ALIGN_BITS);
        (high << ALIGN_BITS) | low
    };
    Ok(base + reduced)
}

// ------------------------------------------------------------- match finder

struct Finder<'a> {
    data: &'a [u8],
    head: Vec<u32>,
    head3: Vec<u32>,
    prev: Vec<u32>,
    hash_bits: u32,
    hash3_bits: u32,
    ins: usize,
}

const NIL: u32 = u32::MAX;

impl<'a> Finder<'a> {
    fn new(data: &'a [u8]) -> Finder<'a> {
        let mut hb = 16u32;
        while (1usize << hb) < data.len() && hb < 20 {
            hb += 1;
        }
        Finder {
            data,
            head: vec![NIL; 1 << hb],
            head3: vec![NIL; 1 << 16],
            prev: vec![NIL; data.len().max(1)],
            hash_bits: hb,
            hash3_bits: 16,
            ins: 0,
        }
    }

    #[inline]
    fn h4(&self, p: usize) -> usize {
        let d = self.data;
        let v = u32::from_le_bytes([d[p], d[p + 1], d[p + 2], d[p + 3]]);
        (v.wrapping_mul(0x9E37_79B1) >> (32 - self.hash_bits)) as usize
    }

    #[inline]
    fn h3(&self, p: usize) -> usize {
        let d = self.data;
        let v = (d[p] as u32) | ((d[p + 1] as u32) << 8) | ((d[p + 2] as u32) << 16);
        (v.wrapping_mul(0x9E37_79B1) >> (32 - self.hash3_bits)) as usize
    }

    /// Make every position below `target` searchable, exactly once: the chain
    /// must never contain the position being searched for, or it would match
    /// itself and loop.
    fn insert_upto(&mut self, target: usize) {
        while self.ins < target {
            let p = self.ins;
            self.insert(p);
            self.ins += 1;
        }
    }

    fn insert(&mut self, p: usize) {
        if p + 4 <= self.data.len() {
            let h = self.h4(p);
            self.prev[p] = self.head[h];
            self.head[h] = p as u32;
        }
        if p + 3 <= self.data.len() {
            let h = self.h3(p);
            self.head3[h] = p as u32;
        }
    }

    fn match_len(&self, a: usize, b: usize, limit: usize) -> usize {
        let d = self.data;
        let mut n = 0usize;
        while n + 8 <= limit {
            let x = u64::from_le_bytes(d[a + n..a + n + 8].try_into().unwrap());
            let y = u64::from_le_bytes(d[b + n..b + n + 8].try_into().unwrap());
            let x = x ^ y;
            if x != 0 {
                return n + (x.trailing_zeros() as usize / 8);
            }
            n += 8;
        }
        while n < limit && d[a + n] == d[b + n] {
            n += 1;
        }
        n
    }

    /// The longest match at `p` for each of up to `want` distinct lengths,
    /// cheapest distance first. Returns at most six candidates.
    fn candidates(&self, p: usize, depth: usize, nice: usize, out: &mut Vec<(usize, u32)>) {
        out.clear();
        let n = self.data.len();
        let limit = (n - p).min(MAX_MATCH);
        if limit < MIN_MATCH {
            return;
        }
        // A three-byte match costs less than four literal bytes only when the
        // distance is tiny, so only the last 3-byte hit is considered.
        if p + 3 <= n {
            let q = self.head3[self.h3(p)];
            if q != NIL {
                let q = q as usize;
                if q < p && p - q <= 0xFFFF {
                    let l = self.match_len(p, q, limit);
                    if l >= 3 {
                        out.push((l, (p - q) as u32));
                    }
                }
            }
        }
        if p + 4 > n {
            return;
        }
        let mut cur = self.head[self.h4(p)];
        let mut best = 2usize;
        let mut steps = 0usize;
        while cur != NIL && steps < depth {
            let q = cur as usize;
            if q >= p {
                break;
            }
            let dist = (p - q) as u32;
            if dist > 0x3FFF_FFFF {
                break;
            }
            let l = self.match_len(p, q, limit);
            if l > best {
                out.push((l, dist));
                best = l;
                if l >= nice || l >= limit {
                    break;
                }
            }
            let next = self.prev[q];
            if next == NIL || next >= cur {
                break;
            }
            cur = next;
            steps += 1;
        }
    }
}

// ------------------------------------------------------------------- parsing

#[derive(Clone, Copy, Debug)]
struct Step {
    len: u16,
    dist: u32,
}

const INF: u32 = u32::MAX / 2;

fn greedy(data: &[u8], depth: usize, nice: usize) -> Vec<Step> {
    let n = data.len();
    let mut f = Finder::new(data);
    let mut out = Vec::with_capacity(n / 4 + 8);
    let mut p = 0usize;
    let mut reps = [1u32; 4];
    let mut cand = Vec::with_capacity(8);
    let mut ahead = Vec::with_capacity(8);
    while p < n {
        f.insert_upto(p);
        let limit = (n - p).min(MAX_MATCH);
        let mut blen = 0usize;
        let mut bdist = 0u32;
        if limit >= 2 {
            for &d in reps.iter() {
                if d > 0 && d as usize <= p {
                    let l = f.match_len(p, p - d as usize, limit);
                    if l >= 2 && l > blen {
                        blen = l;
                        bdist = d;
                    }
                }
            }
        }
        if limit >= MIN_MATCH {
            f.candidates(p, depth, nice, &mut cand);
            if let Some(&(l, d)) = cand.last() {
                if l > blen {
                    blen = l;
                    bdist = d;
                }
            }
        }
        if blen < 2 {
            out.push(Step { len: 1, dist: 0 });
            p += 1;
            continue;
        }
        // One byte of lookahead: a clearly longer match starting next byte wins.
        if p + 1 < n {
            f.insert_upto(p + 1);
            f.candidates(p + 1, depth, nice, &mut ahead);
            if let Some(&(l2, _)) = ahead.last() {
                if l2 > blen + 1 {
                    out.push(Step { len: 1, dist: 0 });
                    p += 1;
                    continue;
                }
            }
        }
        let len = blen.min(MAX_MATCH);
        out.push(Step { len: len as u16, dist: bdist });
        f.insert_upto(p + len);
        let idx = reps.iter().position(|&d| d == bdist);
        match idx {
            Some(i) => {
                let v = reps[i];
                for j in (1..=i).rev() {
                    reps[j] = reps[j - 1];
                }
                reps[0] = v;
            }
            None => {
                reps[3] = reps[2];
                reps[2] = reps[1];
                reps[1] = reps[0];
                reps[0] = bdist;
            }
        }
        p += len;
    }
    out
}

/// Price-driven optimal parse: every position relaxes a literal, the four repeat
/// distances, and the chain's matches, and the cheapest path back from the end
/// becomes the token stream. Prices are in 1/16th of a bit.
fn optimal(data: &[u8], depth: usize, nice: usize) -> Vec<Step> {
    let n = data.len();
    let mut f = Finder::new(data);
    let mut cost = vec![INF; n + 1];
    let mut from_len = vec![0u16; n + 1];
    let mut from_dist = vec![0u32; n + 1];
    cost[0] = 0;
    let reps = [1u32; 4];
    let mut cand = Vec::with_capacity(8);
    const LIT: u32 = 8 * 16;
    let mut p = 0usize;
    while p < n {
        f.insert_upto(p);
        let base = cost[p];
        if base >= INF {
            p += 1;
            continue;
        }
        let limit = (n - p).min(MAX_MATCH);
        let lc = base + LIT;
        if lc < cost[p + 1] {
            cost[p + 1] = lc;
            from_len[p + 1] = 1;
            from_dist[p + 1] = 0;
        }
        if limit >= 2 {
            let mut best_rep = usize::MAX;
            let mut best_rep_len = 0usize;
            for (i, &d) in reps.iter().enumerate() {
                if d == 0 || d as usize > p {
                    continue;
                }
                let l = f.match_len(p, p - d as usize, limit);
                if l > best_rep_len {
                    best_rep_len = l;
                    best_rep = i;
                }
            }
            if best_rep_len >= 2 {
                let d = reps[best_rep];
                let mut l = 2usize;
                while l <= best_rep_len {
                    let c = base + 2 * 16 + l as u32 * 2;
                    if c < cost[p + l] {
                        cost[p + l] = c;
                        from_len[p + l] = l as u16;
                        from_dist[p + l] = d;
                    }
                    l += if l < 16 { 1 } else { 8 };
                }
                let c = base + 2 * 16 + best_rep_len as u32 * 2;
                if c < cost[p + best_rep_len] {
                    cost[p + best_rep_len] = c;
                    from_len[p + best_rep_len] = best_rep_len as u16;
                    from_dist[p + best_rep_len] = d;
                }
            }
        }
        if limit >= MIN_MATCH {
            f.candidates(p, depth, nice, &mut cand);
            for &(l, d) in cand.iter() {
                let slot = pos_slot_of(d);
                let dist_price = 3 * 16 + slot * 6;
                let mut ll = MIN_MATCH;
                while ll <= l {
                    let c = base + dist_price + 3 * 16 + ll as u32;
                    if c < cost[p + ll] {
                        cost[p + ll] = c;
                        from_len[p + ll] = ll as u16;
                        from_dist[p + ll] = d;
                    }
                    ll += if ll < 12 { 1 } else { 8 };
                }
                let c = base + dist_price + 3 * 16 + l as u32;
                if c < cost[p + l] {
                    cost[p + l] = c;
                    from_len[p + l] = l as u16;
                    from_dist[p + l] = d;
                }
            }
        }
        p += 1;
    }
    let mut out = Vec::with_capacity(n / 4 + 8);
    let mut at = n;
    while at > 0 {
        let l = (from_len[at] as usize).max(1);
        out.push(Step { len: l as u16, dist: from_dist[at] });
        at -= l;
    }
    out.reverse();
    out
}

// ------------------------------------------------------------------- encoding

fn encode_with(data: &[u8], steps: &[Step], cap: usize) -> Vec<u8> {
    let mut m = Models::new();
    let mut rc = Encoder::new(cap);
    let mut reps = [1u32; 4];
    let mut state = 0usize;
    let mut p = 0usize;
    for s in steps {
        let pos_state = p & (POS_STATES - 1);
        let len = s.len as usize;
        if len == 1 && s.dist == 0 {
            rc.bit(&mut m.is_match[state * POS_STATES + pos_state], 0);
            let ctx = lit_ctx(data, p);
            let b = data[p] as u32;
            let base = ctx * 0x100;
            enc_tree(&mut m.lit[base..base + 0x100], &mut rc, b, 8);
            state = state_lit(state);
            p += 1;
            continue;
        }
        let len = len.min(MAX_MATCH);
        rc.bit(&mut m.is_match[state * POS_STATES + pos_state], 1);
        let rep_idx = reps.iter().position(|&d| d == s.dist);
        match rep_idx {
            Some(i) => {
                rc.bit(&mut m.is_rep[state], 1);
                if i == 0 {
                    rc.bit(&mut m.is_rep_g0[state], 0);
                } else {
                    rc.bit(&mut m.is_rep_g0[state], 1);
                    if i == 1 {
                        rc.bit(&mut m.is_rep_g1[state], 0);
                    } else {
                        rc.bit(&mut m.is_rep_g1[state], 1);
                        rc.bit(&mut m.is_rep_g2[state], if i == 2 { 0 } else { 1 });
                    }
                }
                m.rep_len.encode(&mut rc, len, 0);
                let v = reps[i];
                for j in (1..=i).rev() {
                    reps[j] = reps[j - 1];
                }
                reps[0] = v;
                state = state_rep(state);
            }
            None => {
                rc.bit(&mut m.is_rep[state], 0);
                m.len.encode(&mut rc, len, pos_state);
                encode_dist(&mut rc, &mut m, s.dist, len);
                reps[3] = reps[2];
                reps[2] = reps[1];
                reps[1] = reps[0];
                reps[0] = s.dist;
                state = state_match(state);
            }
        }
        p += len;
    }
    rc.finish()
}

/// Compress one block. `level` 1-3 parses greedily (fast), 4-9 prices the parse
/// against the probabilities a first pass produced (smaller).
pub fn compress(data: &[u8], level: u8) -> Vec<u8> {
    let (depth, nice) = match level {
        1 => (8usize, 16usize),
        2 => (16, 24),
        3 => (32, 32),
        4 => (48, 48),
        5 => (64, 64),
        6 => (96, 96),
        7 => (128, 128),
        8 => (192, 192),
        _ => (256, 273),
    };
    if level <= 3 {
        let steps = greedy(data, depth, nice);
        return encode_with(data, &steps, data.len() / 2 + 64);
    }
    // Two passes: a greedy parse trains nothing here, but a priced parse after a
    // greedy one costs little and the price model is static, so a single priced
    // pass with a slightly wider search is what actually pays.
    let steps = optimal(data, depth, nice);
    encode_with(data, &steps, data.len() / 2 + 64)
}

pub fn decompress(src: &[u8], raw_len: usize) -> io::Result<Vec<u8>> {
    let mut rc = Decoder::new(src)?;
    let mut m = Models::new();
    let mut out: Vec<u8> = Vec::with_capacity(raw_len + 64);
    let mut reps = [1u32; 4];
    let mut state = 0usize;
    while out.len() < raw_len {
        let p = out.len();
        let pos_state = p & (POS_STATES - 1);
        if rc.bit(&mut m.is_match[state * POS_STATES + pos_state]) == 0 {
            let ctx = lit_ctx(&out, p);
            let base = ctx * 0x100;
            let b = dec_tree(&mut m.lit[base..base + 0x100], &mut rc, 8)?;
            out.push(b as u8);
            state = state_lit(state);
            continue;
        }
        let (len, dist);
        if rc.bit(&mut m.is_rep[state]) == 1 {
            let i = if rc.bit(&mut m.is_rep_g0[state]) == 0 {
                0usize
            } else if rc.bit(&mut m.is_rep_g1[state]) == 0 {
                1
            } else if rc.bit(&mut m.is_rep_g2[state]) == 0 {
                2
            } else {
                3
            };
            len = m.rep_len.decode(&mut rc, 0)?;
            dist = reps[i] as usize;
            let v = reps[i];
            for j in (1..=i).rev() {
                reps[j] = reps[j - 1];
            }
            reps[0] = v;
            state = state_rep(state);
        } else {
            len = m.len.decode(&mut rc, pos_state)?;
            let d = decode_dist(&mut rc, &mut m, len)?;
            dist = d as usize;
            reps[3] = reps[2];
            reps[2] = reps[1];
            reps[1] = reps[0];
            reps[0] = d;
            state = state_match(state);
        }
        if dist == 0 || dist > p || len < 2 {
            return Err(err("corrupt LZ match"));
        }
        let start = p - dist;
        let mut k = 0usize;
        while k < len && out.len() < raw_len {
            let b = out[start + k];
            out.push(b);
            k += 1;
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn roundtrip(data: &[u8], level: u8) {
        let c = compress(data, level);
        let d = decompress(&c, data.len()).expect("decode");
        assert_eq!(d.len(), data.len(), "length at level {level}");
        assert!(d == data, "content at level {level}");
    }

    fn text(n: usize) -> Vec<u8> {
        let words = [
            "the", "quick", "brown", "fox", "jumps", "over", "lazy", "dog", "and", "then", "runs",
            "away", "into", "forest", "where", "no", "one", "can", "find", "it", "again",
        ];
        let mut out = String::new();
        let mut x: u64 = 0x1234_5678;
        while out.len() < n {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            out.push_str(words[(x % words.len() as u64) as usize]);
            out.push(if x % 17 == 0 { '\n' } else { ' ' });
        }
        out.into_bytes()
    }

    #[test]
    fn coder_roundtrips_a_bit_stream() {
        let mut seed = 0xDEAD_BEEFu64;
        let mut rand = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        for trial in 0..20 {
            let mut bits = Vec::new();
            let nbits = 1 + (rand() % 5000) as usize;
            for _ in 0..nbits {
                bits.push(((rand() % 100) < (30 + trial * 3)) as u32);
            }
            let mut e = Encoder::new(1024);
            let mut probs = vec![PROB_TOTAL as u16 / 2; 4];
            for (i, &b) in bits.iter().enumerate() {
                e.bit(&mut probs[i % 4], b);
            }
            let out = e.finish();
            let mut d = Decoder::new(&out).unwrap();
            let mut probs2 = vec![PROB_TOTAL as u16 / 2; 4];
            for (i, &b) in bits.iter().enumerate() {
                let got = d.bit(&mut probs2[i % 4]);
                assert_eq!(got, b, "trial {trial} bit {i}");
            }
        }
    }

    fn check_steps(data: &[u8], steps: &[Step], tag: &str) {
        let mut p = 0usize;
        for st in steps {
            let len = st.len as usize;
            if st.dist == 0 {
                assert_eq!(len, 1, "{tag}: literal with len {len}");
            } else {
                assert!(len >= 2, "{tag}: dist {len}");
                assert!(st.dist as usize <= p, "{tag}: dist {} at {p}", st.dist);
                let s = p - st.dist as usize;
                for k in 0..len {
                    assert_eq!(data[s + k], data[p + k], "{tag}: match at {p} len {len} dist {} byte {k}", st.dist);
                }
            }
            p += len;
        }
        assert_eq!(p, data.len(), "{tag}: steps cover {p} of {}", data.len());
    }

    #[test]
    fn show_first_divergence() {
        let data = text(54);
        let steps = optimal(&data, 96, 96);
        let mut p = 0usize;
        for (i, st) in steps.iter().enumerate() {
            println!("step {i}: p={p} len={} dist={}", st.len, st.dist);
            p += st.len as usize;
        }
        println!("data    {data:?}");
        let c = compress(&data, 6);
        if let Ok(d) = decompress(&c, data.len()) {
            println!("decoded {d:?}");
        }
        let g = greedy(&data, 96, 96);
        let mut p = 0usize;
        for (i, st) in g.iter().enumerate() {
            println!("greedy {i}: p={p} len={} dist={}", st.len, st.dist);
            p += st.len as usize;
        }
    }

    #[test]
    fn parses_are_self_consistent() {
        for len in [8usize, 54, 58, 100, 1000, 49_999] {
            let data = text(len);
            let d = data.len();
            let _ = d;
            check_steps(&data, &greedy(&data, 96, 96), "greedy");
            check_steps(&data, &optimal(&data, 96, 96), "optimal");
        }
    }

    #[test]
    fn direct_and_rev_trees_roundtrip() {
        let mut e = Encoder::new(1024);
        let mut p1 = vec![PROB_TOTAL as u16 / 2; 16];
        let mut p2 = vec![PROB_TOTAL as u16 / 2; 64];
        let vals: Vec<(u32, u32)> = vec![(0, 3), (5, 4), (300, 9), (63, 6), (1, 30)];
        for &(v, n) in &vals {
            enc_rev_tree(&mut p1, &mut e, v & ((1 << n) - 1), n.min(4));
            enc_tree(&mut p2, &mut e, v & ((1 << n) - 1), n.min(6));
            e.direct(v, n);
        }
        let out = e.finish();
        let mut d = Decoder::new(&out).unwrap();
        let mut q1 = vec![PROB_TOTAL as u16 / 2; 16];
        let mut q2 = vec![PROB_TOTAL as u16 / 2; 64];
        for &(v, n) in &vals {
            let a = dec_rev_tree(&mut q1, &mut d, n.min(4));
            let b = dec_tree(&mut q2, &mut d, n.min(6)).unwrap();
            let c = d.direct(n);
            assert_eq!(a, v & ((1 << n.min(4)) - 1), "rev {v}");
            assert_eq!(b, v & ((1 << n.min(6)) - 1), "tree {v}");
            assert_eq!(c, v, "direct {v} {n}");
        }
    }

    #[test]
    fn roundtrips_real_files() {
        let mut files: Vec<std::path::PathBuf> = std::fs::read_dir("src")
            .unwrap()
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.is_file())
            .collect();
        files.push(std::path::PathBuf::from("src/engine/lz.rs"));
        files.push(std::path::PathBuf::from("Cargo.toml"));
        files.sort();
        let mut n = 0;
        for f in files {
            let data = std::fs::read(&f).unwrap();
            for level in [1u8, 6, 9] {
                let c = compress(&data, level);
                match decompress(&c, data.len()) {
                    Ok(d) if d == data => {}
                    Ok(d) => panic!("{} level {level}: {} bytes, differs at {:?}",
                        f.display(), d.len(), d.iter().zip(data.iter()).position(|(a,b)| a != b)),
                    Err(e) => panic!("{} level {level}: {e}", f.display()),
                }
            }
            n += 1;
        }
        assert!(n > 5);
    }

    #[test]
    fn bisect_smallest_roundtrip_failure() {
        for len in 8..4000 {
            let data = text(len);
            let c = compress(&data, 6);
            match decompress(&c, data.len()) {
                Ok(d) if d == data => {}
                Ok(d) => panic!("len {len}: {} bytes out, first difference at {:?}",
                    d.len(), d.iter().zip(data.iter()).position(|(a,b)| a != b)),
                Err(e) => panic!("len {len}: {e}"),
            }
        }
    }

    #[test]
    fn roundtrips_small_and_edge_sizes() {
        for len in [0usize, 1, 2, 3, 4, 5, 7, 8, 9, 15, 64, 255, 4096] {
            let data = text(len);
            for level in [1u8, 6, 9] {
                roundtrip(&data, level);
            }
        }
    }

    #[test]
    fn roundtrips_incompressible() {
        let mut data = vec![0u8; 300_000];
        let mut x: u32 = 99;
        for b in data.iter_mut() {
            x = x.wrapping_mul(1_103_515_245).wrapping_add(12345);
            *b = (x >> 16) as u8;
        }
        roundtrip(&data, 6);
    }

    #[test]
    fn roundtrips_runs_and_repeats() {
        let mut data = Vec::new();
        data.extend(std::iter::repeat_n(b'a', 100_000));
        for i in 0..5000u32 {
            data.extend_from_slice(format!("line {i} of a log\n").as_bytes());
        }
        data.extend_from_slice(&data.clone()[..50_000]);
        roundtrip(&data, 6);
    }

    #[test]
    fn roundtrips_binary_structure() {
        let mut data = Vec::new();
        for i in 0..40_000u32 {
            data.extend_from_slice(&i.to_le_bytes());
            data.push((i % 251) as u8);
        }
        roundtrip(&data, 6);
    }

    #[test]
    fn compresses_text_well() {
        let data = text(1 << 20);
        let c = compress(&data, 6);
        assert!(c.len() < data.len() / 3, "text ratio was {}", c.len() as f64 / data.len() as f64);
    }

    #[test]
    fn truncated_stream_is_reported_not_panicked() {
        let data = text(50_000);
        let c = compress(&data, 6);
        for cut in [1usize, 5, 20, c.len() / 2] {
            let d = decompress(&c[..c.len().saturating_sub(cut).max(1)], data.len());
            match d {
                Ok(v) => assert_eq!(v.len(), data.len()),
                Err(_) => {}
            }
        }
        assert!(decompress(&[], 100).is_err());
    }
}
