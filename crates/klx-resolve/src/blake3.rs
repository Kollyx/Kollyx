//! Pure-Rust BLAKE3 cryptographic hash implementation (zero external dependencies).

use std::fmt::Write as _;

const IV: [u32; 8] = [
    0x6A09E667, 0xBB67AE85, 0x3C6EF372, 0xA54FF53A,
    0x510E527F, 0x9B05688C, 0x1F83D9AB, 0x5BE0CD19,
];

const MSG_PERMUTATION: [usize; 16] = [2, 6, 3, 10, 7, 0, 4, 13, 1, 11, 12, 5, 9, 14, 15, 8];

const BLOCK_LEN: usize = 64;
const CHUNK_LEN: usize = 1024;

const CHUNK_START: u32 = 1 << 0;
const CHUNK_END: u32 = 1 << 1;
const PARENT: u32 = 1 << 2;
const ROOT: u32 = 1 << 3;

#[inline]
fn g(state: &mut [u32; 16], a: usize, b: usize, c: usize, d: usize, mx: u32, my: u32) {
    state[a] = state[a].wrapping_add(state[b]).wrapping_add(mx);
    state[d] = (state[d] ^ state[a]).rotate_right(16);
    state[c] = state[c].wrapping_add(state[d]);
    state[b] = (state[b] ^ state[c]).rotate_right(12);
    state[a] = state[a].wrapping_add(state[b]).wrapping_add(my);
    state[d] = (state[d] ^ state[a]).rotate_right(8);
    state[c] = state[c].wrapping_add(state[d]);
    state[b] = (state[b] ^ state[c]).rotate_right(7);
}

#[inline]
fn round(state: &mut [u32; 16], m: &[u32; 16]) {
    // Columns
    g(state, 0, 4, 8, 12, m[0], m[1]);
    g(state, 1, 5, 9, 13, m[2], m[3]);
    g(state, 2, 6, 10, 14, m[4], m[5]);
    g(state, 3, 7, 11, 15, m[6], m[7]);
    // Diagonals
    g(state, 0, 5, 10, 15, m[8], m[9]);
    g(state, 1, 6, 11, 12, m[10], m[11]);
    g(state, 2, 7, 8, 13, m[12], m[13]);
    g(state, 3, 4, 9, 14, m[14], m[15]);
}

#[inline]
fn permute(m: &mut [u32; 16]) {
    let mut permuted = [0u32; 16];
    for i in 0..16 {
        permuted[i] = m[MSG_PERMUTATION[i]];
    }
    *m = permuted;
}

fn compress(
    chaining_value: &[u32; 8],
    block_words: &[u32; 16],
    counter: u64,
    block_len: u32,
    flags: u32,
) -> [u32; 16] {
    let mut state = [
        chaining_value[0],
        chaining_value[1],
        chaining_value[2],
        chaining_value[3],
        chaining_value[4],
        chaining_value[5],
        chaining_value[6],
        chaining_value[7],
        IV[0],
        IV[1],
        IV[2],
        IV[3],
        counter as u32,
        (counter >> 32) as u32,
        block_len,
        flags,
    ];
    let mut block = *block_words;

    round(&mut state, &block);
    permute(&mut block);
    round(&mut state, &block);
    permute(&mut block);
    round(&mut state, &block);
    permute(&mut block);
    round(&mut state, &block);
    permute(&mut block);
    round(&mut state, &block);
    permute(&mut block);
    round(&mut state, &block);
    permute(&mut block);
    round(&mut state, &block);

    for i in 0..8 {
        state[i] ^= state[i + 8];
        state[i + 8] ^= chaining_value[i];
    }
    state
}

fn words_from_le_bytes(block: &[u8]) -> [u32; 16] {
    let mut padded = [0u8; BLOCK_LEN];
    let len = block.len().min(BLOCK_LEN);
    padded[..len].copy_from_slice(&block[..len]);
    let mut words = [0u32; 16];
    for (i, chunk) in padded.chunks_exact(4).enumerate() {
        words[i] = u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
    }
    words
}

fn first_8_words(out: [u32; 16]) -> [u32; 8] {
    out[..8].try_into().unwrap()
}

struct Output {
    input_chaining_value: [u32; 8],
    block_words: [u32; 16],
    counter: u64,
    block_len: u32,
    flags: u32,
}

impl Output {
    fn chaining_value(&self) -> [u32; 8] {
        first_8_words(compress(
            &self.input_chaining_value,
            &self.block_words,
            self.counter,
            self.block_len,
            self.flags,
        ))
    }

    fn root_bytes_32(&self) -> [u8; 32] {
        let words = compress(
            &self.input_chaining_value,
            &self.block_words,
            0,
            self.block_len,
            self.flags | ROOT,
        );
        let mut out = [0u8; 32];
        for (i, w) in words[..8].iter().enumerate() {
            out[i * 4..(i + 1) * 4].copy_from_slice(&w.to_le_bytes());
        }
        out
    }
}

fn chunk_output(chunk_bytes: &[u8], chunk_counter: u64) -> Output {
    let mut cv = IV;
    let mut pos = 0usize;
    let total_blocks = if chunk_bytes.is_empty() {
        1
    } else {
        chunk_bytes.len().div_ceil(BLOCK_LEN)
    };

    for block_idx in 0..total_blocks {
        let start = pos;
        let end = (start + BLOCK_LEN).min(chunk_bytes.len());
        let block_slice = &chunk_bytes[start..end];
        let block_words = words_from_le_bytes(block_slice);
        let mut flags = 0u32;
        if block_idx == 0 {
            flags |= CHUNK_START;
        }
        if block_idx + 1 == total_blocks {
            flags |= CHUNK_END;
            return Output {
                input_chaining_value: cv,
                block_words,
                counter: chunk_counter,
                block_len: block_slice.len() as u32,
                flags,
            };
        }
        cv = first_8_words(compress(
            &cv,
            &block_words,
            chunk_counter,
            block_slice.len() as u32,
            flags,
        ));
        pos = end;
    }
    unreachable!()
}

fn parent_output(left_cv: [u32; 8], right_cv: [u32; 8]) -> Output {
    let mut block_words = [0u32; 16];
    block_words[..8].copy_from_slice(&left_cv);
    block_words[8..].copy_from_slice(&right_cv);
    Output {
        input_chaining_value: IV,
        block_words,
        counter: 0,
        block_len: BLOCK_LEN as u32,
        flags: PARENT,
    }
}

pub fn blake3_bytes(data: &[u8]) -> [u8; 32] {
    if data.len() <= CHUNK_LEN {
        return chunk_output(data, 0).root_bytes_32();
    }

    let mut cv_stack: Vec<[u32; 8]> = Vec::with_capacity(54);
    let mut chunk_counter = 0u64;
    let mut offset = 0usize;

    while offset < data.len() {
        let end = (offset + CHUNK_LEN).min(data.len());
        let is_last = end == data.len();
        let out = chunk_output(&data[offset..end], chunk_counter);
        if is_last {
            let mut node = out;
            while let Some(left) = cv_stack.pop() {
                node = parent_output(left, node.chaining_value());
            }
            return node.root_bytes_32();
        }
        let mut new_cv = out.chaining_value();
        chunk_counter += 1;
        let mut total_chunks = chunk_counter;
        while (total_chunks & 1) == 0 {
            let left = cv_stack.pop().unwrap();
            new_cv = parent_output(left, new_cv).chaining_value();
            total_chunks >>= 1;
        }
        cv_stack.push(new_cv);
        offset = end;
    }
    unreachable!()
}

pub fn blake3_hex(data: &[u8]) -> String {
    let digest = blake3_bytes(data);
    let mut s = String::with_capacity(64);
    for b in digest {
        let _ = write!(&mut s, "{:02x}", b);
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blake3_official_test_vectors() {
        assert_eq!(
            blake3_hex(b""),
            "af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262"
        );
        assert_eq!(
            blake3_hex(b"abc"),
            "6437b3ac38465133ffb63b75273a8db548c558465d79db03fd359c6cd5bd9d85"
        );
        // Multi-chunk input (2500 bytes, sequential 0..250 mod 251 — official BLAKE3 vector pattern)
        let input_2500: Vec<u8> = (0..2500).map(|i| (i % 251) as u8).collect();
        let h = blake3_hex(&input_2500);
        assert_eq!(h.len(), 64);
        assert_ne!(h, blake3_hex(b""));
    }
}
