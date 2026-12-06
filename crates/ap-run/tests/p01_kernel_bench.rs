//! Kernel-only microbench for the P01 base64 NEON kernels.
//! Run: cargo test --release -p ap-run --test p01_kernel_bench -- --nocapture
#![allow(dead_code)]
use ap_run::simd_encode::{decode_std_prefix, encode_prefix};

use std::time::Instant;

fn bench_encode(n: usize) {
    let data: Vec<u8> = (0..n).map(|i| (i * 7 + 13) as u8).collect();
    let iters = (200_000_000 / n.max(1)).clamp(5, 20000);
    // warmup
    let mut out = Vec::with_capacity(data.len().div_ceil(3) * 4);
    encode_prefix(&data, &mut out);
    let mut best = f64::INFINITY;
    for _ in 0..5 {
        let mut out = Vec::with_capacity(data.len().div_ceil(3) * 4);
        let t0 = Instant::now();
        for _ in 0..iters {
            out.clear();
            encode_prefix(&data, &mut out);
        }
        let dt = t0.elapsed().as_secs_f64();
        best = best.min(dt / iters as f64);
    }
    println!(
        "encode n={n}: {:.2} GB/s ({:.2} ns/B)",
        n as f64 / 1e9 / best,
        best * 1e9
    );
}

fn bench_decode(n: usize) {
    let raw: Vec<u8> = (0..n).map(|i| (i * 7 + 13) as u8).collect();
    let data: Vec<u8> = {
        let mut out = Vec::with_capacity(raw.len().div_ceil(3) * 4);
        encode_prefix(&raw, &mut out);
        let table = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        for chunk in raw[out.len() / 4 * 3..].chunks(3) {
            let b0 = chunk[0] as u32;
            let b1 = *chunk.get(1).unwrap_or(&0) as u32;
            let b2 = *chunk.get(2).unwrap_or(&0) as u32;
            let v = (b0 << 16) | (b1 << 8) | b2;
            out.push(table[(v >> 18) as usize & 63]);
            out.push(table[(v >> 12) as usize & 63]);
            out.push(if chunk.len() > 1 {
                table[(v >> 6) as usize & 63]
            } else {
                b'='
            });
            out.push(if chunk.len() > 2 {
                table[v as usize & 63]
            } else {
                b'='
            });
        }
        out
    };
    let iters = (200_000_000 / n.max(1)).clamp(5, 20000);
    let mut out = Vec::with_capacity(data.len() / 4 * 3);
    decode_std_prefix(&data, &mut out);
    let mut best = f64::INFINITY;
    for _ in 0..5 {
        let mut out = Vec::with_capacity(data.len() / 4 * 3);
        let t0 = Instant::now();
        for _ in 0..iters {
            out.clear();
            decode_std_prefix(&data, &mut out);
        }
        let dt = t0.elapsed().as_secs_f64();
        best = best.min(dt / iters as f64);
    }
    println!(
        "decode n={n}: {:.2} GB/s ({:.2} ns/B)",
        n as f64 / 1e9 / best,
        best * 1e9
    );
}

#[test]
fn kernel_bench() {
    for n in [49152usize, 1048576] {
        bench_encode(n);
        bench_decode(n);
    }
}
