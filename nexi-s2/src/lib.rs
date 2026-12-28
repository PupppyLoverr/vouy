//! NEXI-S2 decision model: pure-Rust, zero-dependency inference runtime.
//!
//! Implements the exact forward pass of the PyTorch reference model
//! (nexiloopofficial/nexi-s2): a shared word-hash embedding, a pre-norm
//! transformer encoder, masked mean pooling, option-attention scoring over
//! typed candidates, and a learned abstain logit.
//!
//! Model file format (little-endian):
//!   [u32 header_len][JSON header][f32 tensor data concatenated in header order]
//! Header JSON: {"d":160,"heads":4,"layers":4,"vocab":4096,"max_cands":32,
//!   "tensors":[{"name":"emb.weight","shape":[4097,160],"offset":0}, ...]}
//! where offset is in floats from the start of the data section.

use std::collections::BTreeMap;
use std::fmt;

pub const VOCAB: usize = 4096;
const EPS: f32 = 1e-5;

#[derive(Debug)]
pub struct Error(pub String);
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result { write!(f, "{}", self.0) }
}
impl std::error::Error for Error {}

fn err<T>(msg: impl Into<String>) -> Result<T, Error> { Err(Error(msg.into())) }

/// FNV-1a 32-bit over each whitespace-separated lowercase word, mod VOCAB.
/// MUST match hash_tok() in the training code exactly.
pub fn hash_tok(text: &str) -> Vec<usize> {
    text.to_lowercase()
        .split_whitespace()
        .map(|w| {
            let mut h: u32 = 2166136261;
            for b in w.as_bytes() {
                h ^= *b as u32;
                h = h.wrapping_mul(16777619);
            }
            (h as usize) % VOCAB
        })
        .collect()
}

struct Tensor {
    shape: Vec<usize>,
    data: Vec<f32>,
}

impl Tensor {
    fn len(&self) -> usize { self.shape.iter().product() }
}

/// Minimal JSON extraction for our own fixed-format header. The header is
/// written by export_s2.py with a fixed key layout; we parse just enough.
fn parse_header(json: &str) -> Result<(usize, usize, usize, Vec<(String, Vec<usize>, usize)>), Error> {
    fn num_after(json: &str, key: &str) -> Result<usize, Error> {
        let pat = format!("\"{}\":", key);
        let pos = json.find(&pat).ok_or_else(|| Error(format!("missing key {}", key)))?;
        let rest = json[pos + pat.len()..].trim_start();
        let end = rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len());
        rest[..end].parse().map_err(|_| Error(format!("bad number for {}", key)))
    }
    let d = num_after(json, "d")?;
    let heads = num_after(json, "heads")?;
    let layers = num_after(json, "layers")?;
    // parse tensor entries: "name":"x" ... "shape":[a,b] ... "offset":N
    let mut tensors = Vec::new();
    let mut rest = json;
    while let Some(p) = rest.find("\"name\": \"") {
        let after = &rest[p + 9..];
        let end = after.find('"').ok_or_else(|| Error("bad name".into()))?;
        let name = after[..end].to_string();
        let sp = after.find("\"shape\": [").ok_or_else(|| Error("bad shape".into()))?;
        let safter = &after[sp + 10..];
        let send = safter.find(']').ok_or_else(|| Error("bad shape end".into()))?;
        let shape: Vec<usize> = safter[..send]
            .split(',')
            .filter_map(|s| s.trim().parse().ok())
            .collect();
        let op = safter.find("\"offset\": ").ok_or_else(|| Error("bad offset".into()))?;
        let oafter = &safter[op + 10..];
        let oend = oafter.find(|c: char| !c.is_ascii_digit()).unwrap_or(oafter.len());
        let offset: usize = oafter[..oend].parse().map_err(|_| Error("bad offset num".into()))?;
        tensors.push((name, shape, offset));
        rest = &safter[op + 10..];
    }
    if tensors.is_empty() { return err("no tensors in header"); }
    Ok((d, heads, layers, tensors))
}

pub struct Model {
    d: usize,
    heads: usize,
    layers: usize,
    t: BTreeMap<String, Tensor>,
}

impl Model {
    pub fn load(bytes: &[u8]) -> Result<Model, Error> {
        if bytes.len() < 4 { return err("file too small"); }
        let hlen = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as usize;
        if bytes.len() < 4 + hlen { return err("truncated header"); }
        let header = std::str::from_utf8(&bytes[4..4 + hlen]).map_err(|_| Error("bad header utf8".into()))?;
        let (d, heads, layers, entries) = parse_header(header)?;
        if (d, heads, layers) != (160, 4, 4) || entries.len() != 53 { return err("unsupported S2 architecture"); }
        let floats = &bytes[4 + hlen..];
        if floats.len() % 4 != 0 { return err("data section not f32 aligned"); }
        let all: Vec<f32> = floats
            .chunks_exact(4)
            .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
            .collect();
        if all.len() != 1_918_561 || all.iter().any(|v| !v.is_finite()) { return err("invalid S2 parameters"); }
        let mut t = BTreeMap::new();
        for (name, shape, offset) in entries {
            let suffix = if let Some(rest) = name.strip_prefix("enc.layers.") {
                let Some((index, key)) = rest.split_once('.') else { return err("invalid layer") };
                if !matches!(index, "0"|"1"|"2"|"3") { return err("invalid layer index"); }
                key
            } else { name.as_str() };
            let expected: &[usize] = match suffix {
                "emb.weight" => &[4097,160],
                "norm1.weight" | "norm1.bias" | "norm2.weight" | "norm2.bias" | "self_attn.out_proj.bias" | "linear2.bias" | "cand_pool.bias" => &[160],
                "self_attn.in_proj_weight" => &[480,160],
                "self_attn.in_proj_bias" => &[480],
                "self_attn.out_proj.weight" | "cand_pool.weight" => &[160,160],
                "linear1.weight" => &[640,160],
                "linear1.bias" => &[640],
                "linear2.weight" => &[160,640],
                "abstain.weight" => &[1,160],
                "abstain.bias" => &[1],
                _ => return err("unknown tensor"),
            };
            let global = matches!(suffix,"emb.weight"|"cand_pool.weight"|"cand_pool.bias"|"abstain.weight"|"abstain.bias");
            if global != (suffix == name) || shape != expected || t.contains_key(&name) { return err("invalid tensor"); }
            let len: usize = expected.iter().product();
            if offset > all.len() - len { return err(format!("tensor {} out of range", name)); }
            t.insert(name, Tensor { shape, data: all[offset..offset + len].to_vec() });
        }
        Ok(Model { d, heads, layers, t })
    }

    pub fn load_file(path: &std::path::Path) -> Result<Model, Error> {
        if std::fs::metadata(path).map_err(|e| Error(e.to_string()))?.len() > 8_000_000 { return err("checkpoint too large"); }
        let bytes = std::fs::read(path).map_err(|e| Error(format!("read {}: {}", path.display(), e)))?;
        Model::load(&bytes)
    }

    fn tensor(&self, name: &str) -> Result<&Tensor, Error> {
        self.t.get(name).ok_or_else(|| Error(format!("missing tensor {}", name)))
    }

    // ---- math helpers ----

    fn embed(&self, ids: &[usize], max_len: usize) -> Vec<Vec<f32>> {
        // rows: max_len positions; positions past ids.len() stay zero (padded)
        let emb = self.tensor("emb.weight").unwrap();
        let d = self.d;
        let mut out = vec![vec![0.0f32; d]; max_len];
        for (i, id) in ids.iter().enumerate() {
            let row = &emb.data[id * d..(id + 1) * d];
            out[i].copy_from_slice(row);
        }
        out
    }

    fn layer_norm(x: &[f32], w: &[f32], b: &[f32]) -> Vec<f32> {
        let n = x.len() as f32;
        let mean: f32 = x.iter().sum::<f32>() / n;
        let var: f32 = x.iter().map(|v| (v - mean) * (v - mean)).sum::<f32>() / n;
        let inv = 1.0 / (var + EPS).sqrt();
        x.iter().enumerate().map(|(i, v)| (v - mean) * inv * w[i] + b[i]).collect()
    }

    fn linear(x: &[f32], w: &Tensor, b: &[f32]) -> Vec<f32> {
        // w shape [out, in]; y = W x + b
        let (out_dim, in_dim) = (w.shape[0], w.shape[1]);
        let mut y = vec![0.0f32; out_dim];
        for o in 0..out_dim {
            let row = &w.data[o * in_dim..(o + 1) * in_dim];
            let mut acc = b[o];
            for i in 0..in_dim { acc += row[i] * x[i]; }
            y[o] = acc;
        }
        y
    }

    fn linear_no_bias(x: &[f32], w: &Tensor) -> Vec<f32> {
        let (out_dim, in_dim) = (w.shape[0], w.shape[1]);
        let mut y = vec![0.0f32; out_dim];
        for o in 0..out_dim {
            let row = &w.data[o * in_dim..(o + 1) * in_dim];
            let mut acc = 0.0f32;
            for i in 0..in_dim { acc += row[i] * x[i]; }
            y[o] = acc;
        }
        y
    }

    /// One pre-norm transformer encoder layer over a padded sequence.
    /// mask[i] == true means position i is padding (keys/values excluded).
    fn enc_layer(&self, idx: usize, seq: &[Vec<f32>], mask: &[bool]) -> Result<Vec<Vec<f32>>, Error> {
        let p = |suffix: &str| format!("enc.layers.{}.{}", idx, suffix);
        let d = self.d;
        let norm1w = &self.tensor(&p("norm1.weight"))?.data;
        let norm1b = &self.tensor(&p("norm1.bias"))?.data;
        let inpw = self.tensor(&p("self_attn.in_proj_weight"))?.clone_shape_data();
        let inpb = self.tensor(&p("self_attn.in_proj_bias"))?.data.clone();
        let outw = self.tensor(&p("self_attn.out_proj.weight"))?.clone_shape_data();
        let outb = self.tensor(&p("self_attn.out_proj.bias"))?.data.clone();
        let norm2w = &self.tensor(&p("norm2.weight"))?.data;
        let norm2b = &self.tensor(&p("norm2.bias"))?.data;
        let l1w = self.tensor(&p("linear1.weight"))?.clone_shape_data();
        let l1b = self.tensor(&p("linear1.bias"))?.data.clone();
        let l2w = self.tensor(&p("linear2.weight"))?.clone_shape_data();
        let l2b = self.tensor(&p("linear2.bias"))?.data.clone();

        let t = seq.len();
        let head_dim = d / self.heads;
        // self-attention with pre-norm, per position
        let mut attn_out: Vec<Vec<f32>> = Vec::with_capacity(t);
        // precompute qkv for all positions
        let mut qs = vec![vec![0.0f32; d]; t];
        let mut ks = vec![vec![0.0f32; d]; t];
        let mut vs = vec![vec![0.0f32; d]; t];
        for i in 0..t {
            if mask[i] { continue; }
            let xn = Self::layer_norm(&seq[i], norm1w, norm1b);
            let qkv = Self::linear(&xn, &inpw, &inpb);
            qs[i] = qkv[..d].to_vec();
            ks[i] = qkv[d..2 * d].to_vec();
            vs[i] = qkv[2 * d..].to_vec();
        }
        for i in 0..t {
            if mask[i] {
                attn_out.push(vec![0.0f32; d]);
                continue;
            }
            let mut acc = vec![0.0f32; d];
            for h in 0..self.heads {
                let base = h * head_dim;
                // attention weights over valid keys
                let mut scores = Vec::with_capacity(t);
                let mut maxs = f32::NEG_INFINITY;
                for j in 0..t {
                    if mask[j] { scores.push(f32::NEG_INFINITY); continue; }
                    let mut dot = 0.0f32;
                    for k in 0..head_dim { dot += qs[i][base + k] * ks[j][base + k]; }
                    dot /= (head_dim as f32).sqrt();
                    if dot > maxs { maxs = dot; }
                    scores.push(dot);
                }
                let mut sum = 0.0f32;
                let mut wts = vec![0.0f32; t];
                for j in 0..t {
                    if mask[j] { continue; }
                    let e = (scores[j] - maxs).exp();
                    wts[j] = e;
                    sum += e;
                }
                for j in 0..t {
                    if mask[j] { continue; }
                    let w = wts[j] / sum;
                    for k in 0..head_dim { acc[base + k] += w * vs[j][base + k]; }
                }
            }
            attn_out.push(Self::linear(&acc, &outw, &outb));
        }
        // residual 1
        let mut x: Vec<Vec<f32>> = seq.to_vec();
        for i in 0..t {
            if mask[i] { continue; }
            for k in 0..d { x[i][k] += attn_out[i][k]; }
        }
        // ffn with pre-norm + residual
        for i in 0..t {
            if mask[i] { continue; }
            let xn = Self::layer_norm(&x[i], norm2w, norm2b);
            let h1 = Self::linear(&xn, &l1w, &l1b);
            let h1r: Vec<f32> = h1.iter().map(|v| if *v > 0.0 { *v } else { 0.0 }).collect();
            let h2 = Self::linear(&h1r, &l2w, &l2b);
            for k in 0..d { x[i][k] += h2[k]; }
        }
        Ok(x)
    }

    /// Encode a token list -> pooled embedding (masked mean over real tokens).
    fn encode(&self, ids: &[usize], max_len: usize) -> Result<Vec<f32>, Error> {
        let mut seq = self.embed(ids, max_len);
        let mask: Vec<bool> = (0..max_len).map(|i| i >= ids.len()).collect();
        for l in 0..self.layers {
            seq = self.enc_layer(l, &seq, &mask)?;
        }
        let d = self.d;
        let mut pooled = vec![0.0f32; d];
        let nreal = ids.len().max(1) as f32;
        for i in 0..ids.len() {
            for k in 0..d { pooled[k] += seq[i][k]; }
        }
        for k in 0..d { pooled[k] /= nreal; }
        Ok(pooled)
    }

    /// Full decision. candidates: (action, label) pairs.
    /// Returns per-candidate probabilities (softmax over real candidates),
    /// best index, abstain probability.
    pub fn decide(&self, goal: &str, candidates: &[(&str, &str)]) -> Result<Decision, Error> {
        if candidates.is_empty() { return err("no candidates"); }
        let goal_ids = hash_tok(goal);
        let goal_h = self.encode(&goal_ids, goal_ids.len().max(1))?;
        // candidates encode independently — parallelize across cores with
        // std threads (scoped, no dependencies). Decision latency is the
        // product's core claim, so this matters.
        let cpw = self.tensor("cand_pool.weight")?;
        let cpb = self.tensor("cand_pool.bias")?.data.clone();
        let ncpu = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4);
        let chunks = if candidates.len() >= 4 && ncpu > 1 {
            ncpu.min(candidates.len())
        } else { 1 };
        let chunk_size = candidates.len().div_ceil(chunks);
        let mut cand_hs: Vec<Vec<f32>> = vec![Vec::new(); candidates.len()];
        {
            let slots: Vec<&mut [Vec<f32>]> = cand_hs.chunks_mut(chunk_size).collect();
            let cand_chunks: Vec<&[(&str, &str)]> = candidates.chunks(chunk_size).collect();
            let cpw_ref = &cpw;
            let cpb_ref = &cpb;
            let self_ref = &self;
            let mut results: Vec<Result<(), Error>> = Vec::new();
            std::thread::scope(|s| {
                let mut handles = Vec::new();
                for (slot, cc) in slots.into_iter().zip(cand_chunks.into_iter()) {
                    handles.push(s.spawn(move || -> Result<(), Error> {
                        for (i, (action, label)) in cc.iter().enumerate() {
                            let text = format!("{} {}", action, label);
                            let ids = hash_tok(&text);
                            let h = self_ref.encode(&ids, ids.len().max(1))?;
                            slot[i] = Self::linear(&h, cpw_ref, cpb_ref);
                        }
                        Ok(())
                    }));
                }
                for h in handles {
                    results.push(h.join().unwrap_or_else(|_| Err(Error("thread panic".into()))));
                }
            });
            for r in results { r?; }
        }
        let scale = (self.d as f32).sqrt();
        let mut scores = Vec::with_capacity(candidates.len());
        for h in &cand_hs {
            let mut dot = 0.0f32;
            for k in 0..self.d { dot += goal_h[k] * h[k]; }
            scores.push(dot / scale);
        }
        let maxs = scores.iter().cloned().fold(f32::NEG_INFINITY, f32::max);
        let mut exps: Vec<f32> = scores.iter().map(|s| (s - maxs).exp()).collect();
        let sum: f32 = exps.iter().sum();
        for e in exps.iter_mut() { *e /= sum; }
        // abstain input: goal + attention-mixed candidate embedding
        let mut mix = vec![0.0f32; self.d];
        for (w, h) in exps.iter().zip(cand_hs.iter()) {
            for k in 0..self.d { mix[k] += w * h[k]; }
        }
        let mut ain = goal_h.clone();
        for k in 0..self.d { ain[k] += mix[k]; }
        let abw = self.tensor("abstain.weight")?;
        let abb = self.tensor("abstain.bias")?.data.clone();
        let logit = Self::linear(&ain, abw, &abb)[0];
        let ab_p = 1.0 / (1.0 + (-logit).exp());
        if !ab_p.is_finite() || exps.iter().any(|p| !p.is_finite()) { return err("invalid model output"); }
        let best = exps.iter().enumerate().max_by(|a, b| a.1.partial_cmp(b.1).unwrap()).map(|(i, _)| i).unwrap();
        Ok(Decision { probs: exps, best, abstain_prob: ab_p })
    }
}

pub struct Decision {
    pub probs: Vec<f32>,
    pub best: usize,
    pub abstain_prob: f32,
}

impl Decision {
    /// trained abstain threshold
    pub fn abstained(&self) -> bool { self.abstain_prob > 0.5 }
    pub fn choice(&self) -> Option<usize> { if self.abstained() { None } else { Some(self.best) } }
}

trait CloneShapeData {
    fn clone_shape_data(&self) -> Tensor;
}
impl CloneShapeData for Tensor {
    fn clone_shape_data(&self) -> Tensor {
        Tensor { shape: self.shape.clone(), data: self.data.clone() }
    }
}
