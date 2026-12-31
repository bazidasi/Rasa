//! Mozilla Bergamot (Firefox Translations) Persian <-> English,
//! pure-Rust float inference over the intgemm8 Marian model.
//! Model files are downloaded once (see translate.rs) and verified by
//! SHA-256; translation is then fully offline. Bergamot models are
//! MPL-2.0 (Mozilla). Architecture: tiny transformer encoder (6 layers,
//! dim 256, 8 heads, FFN 1536) + 2-layer SSRU decoder, tied embeddings,
//! greedy decoding over the full 32k vocabulary.

use std::collections::HashMap;
use std::path::Path;

const DIM: usize = 256;
const HEADS: usize = 8;
const HD: usize = DIM / HEADS;
const ENC_LAYERS: usize = 6;
const DEC_LAYERS: usize = 2;

struct Tensor {
    shape: Vec<usize>,
    data: Vec<u8>,
}

struct MarianModel {
    items: HashMap<String, Tensor>,
}

impl MarianModel {
    fn load(path: &Path) -> Result<Self, String> {
        let d = std::fs::read(path).map_err(|e| format!("bergamot model: {e}"))?;
        let mut off = 0usize;
        let u64_at = |off: &mut usize| -> Result<u64, String> {
            let bytes = d
                .get(*off..*off + 8)
                .ok_or("bergamot model truncated")?;
            *off += 8;
            Ok(u64::from_le_bytes(bytes.try_into().unwrap()))
        };
        let _version = u64_at(&mut off)?;
        let n = u64_at(&mut off)? as usize;
        let mut heads = Vec::with_capacity(n);
        for _ in 0..n {
            let name_len = u64_at(&mut off)? as usize;
            let _ty = u64_at(&mut off)?;
            let shape_len = u64_at(&mut off)? as usize;
            let data_len = u64_at(&mut off)? as usize;
            heads.push((name_len, shape_len, data_len));
        }
        let mut names = Vec::with_capacity(n);
        for (name_len, _, _) in &heads {
            let raw = d
                .get(off..off + name_len.saturating_sub(1))
                .ok_or("bergamot model truncated")?;
            names.push(String::from_utf8_lossy(raw).into_owned());
            off += name_len;
        }
        let mut shapes = Vec::with_capacity(n);
        for (_, shape_len, _) in &heads {
            let mut shape = Vec::with_capacity(*shape_len);
            for _ in 0..*shape_len {
                let bytes = d.get(off..off + 4).ok_or("bergamot model truncated")?;
                shape.push(i32::from_le_bytes(bytes.try_into().unwrap()) as usize);
                off += 4;
            }
            shapes.push(shape);
        }
        let offset = u64_at(&mut off)? as usize;
        // Marian binary layout (validated against the shipped en<->fa
        // models): after the offset field, item data starts `offset`
        // bytes later; the final item ends exactly at EOF.
        off += offset;
        let mut items = HashMap::with_capacity(n);
        for (i, name) in names.into_iter().enumerate() {
            let data_len = heads[i].2;
            let data = d
                .get(off..off + data_len)
                .ok_or("bergamot model truncated")?
                .to_vec();
            items.insert(
                name,
                Tensor {
                    shape: shapes[i].clone(),
                    data,
                },
            );
            off += data_len;
        }
        Ok(Self { items })
    }

    fn floats(&self, name: &str) -> Result<Vec<f32>, String> {
        let t = self
            .items
            .get(name)
            .ok_or_else(|| format!("bergamot missing {name}"))?;
        let count: usize = t.shape.iter().product();
        let mut out = Vec::with_capacity(count);
        for i in 0..count {
            let bytes = t
                .data
                .get(i * 4..i * 4 + 4)
                .ok_or("bergamot tensor truncated")?;
            out.push(f32::from_le_bytes(bytes.try_into().unwrap()));
        }
        Ok(out)
    }

    /// Dequantized K x N matrix (stored transposed int8 + quantMultB).
    fn mat(&self, name: &str) -> Result<Vec<f32>, String> {
        let t = self
            .items
            .get(name)
            .ok_or_else(|| format!("bergamot missing {name}"))?;
        if t.shape.len() != 2 {
            return Err(format!("bergamot {name} not a matrix"));
        }
        let (k, n) = (t.shape[0], t.shape[1]);
        let qbytes = t
            .data
            .get(k * n..k * n + 4)
            .ok_or("bergamot tensor truncated")?;
        let q = f32::from_le_bytes(qbytes.try_into().unwrap());
        let mut out = vec![0f32; k * n];
        for nn in 0..n {
            for kk in 0..k {
                out[kk * n + nn] = t.data[nn * k + kk] as i8 as f32 / q;
            }
        }
        Ok(out)
    }

    /// (scaled input embedding, raw output embedding), vocab x DIM.
    fn embeddings(&self) -> Result<(Vec<f32>, Vec<f32>, usize), String> {
        let t = self.items.get("Wemb").ok_or("bergamot missing Wemb")?;
        let (vocab, dim) = (t.shape[0], t.shape[1]);
        if dim != DIM {
            return Err(format!("bergamot dim {dim} != {DIM}"));
        }
        let qbytes = t
            .data
            .get(vocab * dim..vocab * dim + 4)
            .ok_or("bergamot tensor truncated")?;
        let q = f32::from_le_bytes(qbytes.try_into().unwrap());
        let scale = (DIM as f32).sqrt() / q;
        let mut scaled = vec![0f32; vocab * dim];
        let mut raw = vec![0f32; vocab * dim];
        for i in 0..vocab * dim {
            let v = t.data[i] as i8 as f32;
            scaled[i] = v * scale;
            raw[i] = v / q;
        }
        Ok((scaled, raw, vocab))
    }
}

fn position(p: usize, out: &mut [f32]) {
    let half = DIM / 2;
    let inc = 10000f32.ln() / (half - 1) as f32;
    for i in 0..half {
        let v = p as f32 * (-(i as f32) * inc).exp();
        out[i] = v.sin();
        out[i + half] = v.cos();
    }
}

fn layer_norm(x: &mut [f32], rows: usize, gamma: &[f32], beta: &[f32]) {
    for r in 0..rows {
        let row = &mut x[r * DIM..(r + 1) * DIM];
        let mean = row.iter().sum::<f32>() / DIM as f32;
        let var = row.iter().map(|v| (v - mean).powi(2)).sum::<f32>() / DIM as f32;
        let inv = 1.0 / (var + 1e-6).sqrt();
        for i in 0..DIM {
            row[i] = (row[i] - mean) * inv * gamma[i] + beta[i];
        }
    }
}

/// y = x (rows x k) @ w (k x n) + bias
fn linear(x: &[f32], rows: usize, k: usize, w: &[f32], n: usize, bias: Option<&[f32]>) -> Vec<f32> {
    let mut y = vec![0f32; rows * n];
    for r in 0..rows {
        for kk in 0..k {
            let xv = x[r * k + kk];
            if xv == 0.0 {
                continue;
            }
            let wrow = &w[kk * n..(kk + 1) * n];
            let yrow = &mut y[r * n..(r + 1) * n];
            for nn in 0..n {
                yrow[nn] += xv * wrow[nn];
            }
        }
        if let Some(b) = bias {
            for nn in 0..n {
                y[r * n + nn] += b[nn];
            }
        }
    }
    y
}

fn attention(q: &[f32], tq: usize, k: &[f32], v: &[f32], tk: usize) -> Vec<f32> {
    let mut out = vec![0f32; tq * DIM];
    let scale = 1.0 / (HD as f32).sqrt();
    let mut scores = vec![0f32; tk];
    for h in 0..HEADS {
        for i in 0..tq {
            let mut max = f32::NEG_INFINITY;
            for j in 0..tk {
                let mut s = 0f32;
                for d in 0..HD {
                    s += q[i * DIM + h * HD + d] * k[j * DIM + h * HD + d];
                }
                s *= scale;
                scores[j] = s;
                if s > max {
                    max = s;
                }
            }
            let mut sum = 0f32;
            for s in scores.iter_mut() {
                *s = (*s - max).exp();
                sum += *s;
            }
            for j in 0..tk {
                let w = scores[j] / sum;
                for d in 0..HD {
                    out[i * DIM + h * HD + d] += w * v[j * DIM + h * HD + d];
                }
            }
        }
    }
    out
}

struct LayerWeights {
    // (weight KxN, bias) triples resolved at load so translate() is math only.
    mats: HashMap<String, Vec<f32>>,
    vecs: HashMap<String, Vec<f32>>,
}

pub struct Bergamot {
    sp: sentencepiece_rs::SentencePieceProcessor,
    emb_scaled: Vec<f32>,
    emb_raw: Vec<f32>,
    vocab: usize,
    logit_bias: Vec<f32>,
    w: LayerWeights,
}

impl Bergamot {
    pub fn load(model_path: &Path, vocab_path: &Path) -> Result<Self, String> {
        let model = MarianModel::load(model_path)?;
        let (emb_scaled, emb_raw, vocab) = model.embeddings()?;
        let mut mats = HashMap::new();
        let mut vecs = HashMap::new();
        let mut need_mat = |name: String| -> Result<(), String> {
            let m = model.mat(&name)?;
            mats.insert(name, m);
            Ok(())
        };
        let mut need_vec = |name: String| -> Result<(), String> {
            let v = model.floats(&name)?;
            vecs.insert(name, v);
            Ok(())
        };
        for l in 1..=ENC_LAYERS {
            let p = format!("encoder_l{l}");
            for wname in ["self_Wq", "self_Wk", "self_Wv", "self_Wo", "ffn_W1", "ffn_W2"] {
                need_mat(format!("{p}_{wname}"))?;
            }
            for vname in [
                "self_bq", "self_bk", "self_bv", "self_bo", "ffn_b1", "ffn_b2",
                "self_Wo_ln_scale", "self_Wo_ln_bias", "ffn_ffn_ln_scale", "ffn_ffn_ln_bias",
            ] {
                need_vec(format!("{p}_{vname}"))?;
            }
        }
        for l in 1..=DEC_LAYERS {
            let p = format!("decoder_l{l}");
            for wname in [
                "rnn_W", "rnn_Wf", "context_Wq", "context_Wk", "context_Wv", "context_Wo",
                "ffn_W1", "ffn_W2",
            ] {
                need_mat(format!("{p}_{wname}"))?;
            }
            for vname in [
                "rnn_bf", "context_bq", "context_bk", "context_bv", "context_bo", "ffn_b1",
                "ffn_b2", "rnn_ffn_ln_scale", "rnn_ffn_ln_bias", "context_Wo_ln_scale",
                "context_Wo_ln_bias", "ffn_ffn_ln_scale", "ffn_ffn_ln_bias",
            ] {
                need_vec(format!("{p}_{vname}"))?;
            }
        }
        let logit_bias = model.floats("decoder_ff_logit_out_b")?;
        Ok(Self {
            sp: sentencepiece_rs::SentencePieceProcessor::open(vocab_path)
                .map_err(|e| format!("bergamot vocab: {e}"))?,
            emb_scaled,
            emb_raw,
            vocab,
            logit_bias,
            w: LayerWeights { mats, vecs },
        })
    }

    fn lin(&self, x: &[f32], rows: usize, k: usize, wname: &str, bname: Option<&str>) -> Vec<f32> {
        let w = &self.w.mats[wname];
        let n = w.len() / k;
        linear(x, rows, k, w, n, bname.map(|b| self.w.vecs[b].as_slice()))
    }

    fn ffn(&self, x: &[f32], rows: usize, p: &str) -> Vec<f32> {
        let mut h = self.lin(x, rows, DIM, &format!("{p}_ffn_W1"), Some(&format!("{p}_ffn_b1")));
        for v in h.iter_mut() {
            *v = v.max(0.0);
        }
        let ffn_dim = h.len() / rows;
        let y = self.lin(&h, rows, ffn_dim, &format!("{p}_ffn_W2"), Some(&format!("{p}_ffn_b2")));
        let mut out: Vec<f32> = x.iter().zip(&y).map(|(a, b)| a + b).collect();
        layer_norm(
            &mut out,
            rows,
            &self.w.vecs[&format!("{p}_ffn_ffn_ln_scale")],
            &self.w.vecs[&format!("{p}_ffn_ffn_ln_bias")],
        );
        out
    }

    pub fn translate(&mut self, text: &str) -> Result<String, String> {
        let text = text.trim();
        if text.is_empty() {
            return Ok(String::new());
        }
        let eos = self.sp.eos_id().unwrap_or(0);
        let mut ids = self.sp.encode_to_ids(text).map_err(|e| e.to_string())?;
        ids.push(eos);
        let t = ids.len();
        let mut x = vec![0f32; t * DIM];
        let mut pos = vec![0f32; DIM];
        for (p, id) in ids.iter().enumerate() {
            let id = (*id).min(self.vocab - 1);
            position(p, &mut pos);
            for i in 0..DIM {
                x[p * DIM + i] = self.emb_scaled[id * DIM + i] + pos[i];
            }
        }
        for l in 1..=ENC_LAYERS {
            let p = format!("encoder_l{l}");
            let q = self.lin(&x, t, DIM, &format!("{p}_self_Wq"), Some(&format!("{p}_self_bq")));
            let k = self.lin(&x, t, DIM, &format!("{p}_self_Wk"), Some(&format!("{p}_self_bk")));
            let v = self.lin(&x, t, DIM, &format!("{p}_self_Wv"), Some(&format!("{p}_self_bv")));
            let a = attention(&q, t, &k, &v, t);
            let o = self.lin(&a, t, DIM, &format!("{p}_self_Wo"), Some(&format!("{p}_self_bo")));
            let mut y: Vec<f32> = x.iter().zip(&o).map(|(a, b)| a + b).collect();
            layer_norm(
                &mut y,
                t,
                &self.w.vecs[&format!("{p}_self_Wo_ln_scale")],
                &self.w.vecs[&format!("{p}_self_Wo_ln_bias")],
            );
            x = self.ffn(&y, t, &p);
        }
        let enc = x;
        let mut ctx = Vec::with_capacity(DEC_LAYERS);
        for l in 1..=DEC_LAYERS {
            let p = format!("decoder_l{l}");
            let k = self.lin(&enc, t, DIM, &format!("{p}_context_Wk"), Some(&format!("{p}_context_bk")));
            let v = self.lin(&enc, t, DIM, &format!("{p}_context_Wv"), Some(&format!("{p}_context_bv")));
            ctx.push((k, v));
        }
        let mut cells = vec![vec![0f32; DIM]; DEC_LAYERS];
        let mut last: Option<usize> = None;
        let mut out_ids: Vec<usize> = Vec::new();
        let max_steps = (t * 2 + 16).min(160);
        for step in 0..max_steps {
            position(step, &mut pos);
            let mut row = vec![0f32; DIM];
            for i in 0..DIM {
                row[i] = pos[i]
                    + last.map_or(0.0, |id| self.emb_scaled[id.min(self.vocab - 1) * DIM + i]);
            }
            let mut x = row;
            for l in 1..=DEC_LAYERS {
                let p = format!("decoder_l{l}");
                let xw = self.lin(&x, 1, DIM, &format!("{p}_rnn_W"), None);
                let xf = self.lin(&x, 1, DIM, &format!("{p}_rnn_Wf"), Some(&format!("{p}_rnn_bf")));
                let cell = &mut cells[l - 1];
                let mut y = vec![0f32; DIM];
                for i in 0..DIM {
                    let f = 1.0 / (1.0 + (-xf[i]).exp());
                    cell[i] = f * cell[i] + (1.0 - f) * xw[i];
                    y[i] = cell[i].max(0.0) + x[i];
                }
                layer_norm(
                    &mut y,
                    1,
                    &self.w.vecs[&format!("{p}_rnn_ffn_ln_scale")],
                    &self.w.vecs[&format!("{p}_rnn_ffn_ln_bias")],
                );
                let q = self.lin(&y, 1, DIM, &format!("{p}_context_Wq"), Some(&format!("{p}_context_bq")));
                let a = attention(&q, 1, &ctx[l - 1].0, &ctx[l - 1].1, t);
                let o = self.lin(&a, 1, DIM, &format!("{p}_context_Wo"), Some(&format!("{p}_context_bo")));
                let mut z: Vec<f32> = y.iter().zip(&o).map(|(a, b)| a + b).collect();
                layer_norm(
                    &mut z,
                    1,
                    &self.w.vecs[&format!("{p}_context_Wo_ln_scale")],
                    &self.w.vecs[&format!("{p}_context_Wo_ln_bias")],
                );
                x = self.ffn(&z, 1, &p);
            }
            let mut best = 0usize;
            let mut best_v = f32::NEG_INFINITY;
            for id in 0..self.vocab {
                let mut s = self.logit_bias.get(id).copied().unwrap_or(0.0);
                let erow = &self.emb_raw[id * DIM..(id + 1) * DIM];
                for i in 0..DIM {
                    s += erow[i] * x[i];
                }
                if s > best_v {
                    best_v = s;
                    best = id;
                }
            }
            if best == eos {
                break;
            }
            out_ids.push(best);
            last = Some(best);
        }
        self.sp
            .decode_ids(&out_ids)
            .map(|s| s.trim().to_string())
            .map_err(|e| e.to_string())
    }
}
