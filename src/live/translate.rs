//! Offline Persian <-> English translation. Two user-selectable
//! engines: Mozilla Bergamot (light, ~18 MB per direction, MPL-2.0,
//! pure-Rust inference in bergamot.rs) and OPUS-MT ONNX int8 (quality,
//! ~372 MB per direction, Apache-2.0). Model packs download once, on
//! first use, into the app-data dir and are verified by SHA-256;
 //! afterwards translation is fully offline.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use super::bergamot::Bergamot;
use crate::storage::config::TranslationModel;
use crate::storage::paths;
use crate::update::transport::{compute_file_sha256, download_file_with_progress};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    EnFa,
    FaEn,
}

struct Pack {
    base: &'static str,
    dir_name: &'static str,
    files: [(&'static str, &'static str); 5],
    bytes: u64,
    target_token: i64,
    unk: i64,
    eos: i64,
    pad: i64,
}

fn pack(direction: Direction) -> Pack {
    match direction {
        Direction::EnFa => Pack {
            base: "https://huggingface.co/parseh/opus-mt-deu_eng_fra_por_spa-iir/resolve/577d72e2525cf04b2fa5c12012c626610d7e30ea",
            dir_name: "opus-mt-en-fa",
            files: [
                ("encoder_model.int8.onnx", "0cbd6352a144348b6cf56011322a6044d76648d2e674486ed4e03e86148439db"),
                ("decoder_model_merged.int8.onnx", "9e3f21d55c3bef980baf40b203a0a0cdf30e60c3acb430e1a3392d221db80a62"),
                ("source.spm", "53c59218af2fc5810fc2016b81e59f0292761116929ace43d998350513d874f3"),
                ("target.spm", "40c5f34005866ed800b90815e0c220112e5e3e6044eedaf37d9fa03b0e77a21b"),
                ("vocab.json", "8638b70ceabde227807dd253c59debf37726c54ccca18a859461dfdada31e2a8"),
            ],
            bytes: 371_930_894,
            target_token: 802,
            unk: 725,
            eos: 467,
            pad: 62089,
        },
        Direction::FaEn => Pack {
            base: "https://huggingface.co/parseh/opus-mt-ira-deu_eng_fra_por_spa/resolve/062d1c2bd56929c86a348b93e8f6a635e0beeade",
            dir_name: "opus-mt-fa-en",
            files: [
                ("encoder_model.int8.onnx", "0968226f3f907ace326a1191f247b632c8a031fc2a59e4e0aca719760a085384"),
                ("decoder_model_merged.int8.onnx", "e7cc3fe6f504154aab95ceaaba1a920dabd217fbfced4b0ec26df42c383b69c3"),
                ("source.spm", "467f88a72be71e523bca01c4ffd970d3466ff3d405b91c6e12f607570ed06dba"),
                ("target.spm", "ac3b523a6d0e93e46954b126e38bc2fbb9dd285fb312c3fdc8b319fddc3d299a"),
                ("vocab.json", "3fa752fca8c4f28a4379396108cd1a954b210d8ff196ebd1618b0bb45a2af83b"),
            ],
            bytes: 370_145_154,
            target_token: 778,
            unk: 760,
            eos: 502,
            pad: 60955,
        },
    }
}

struct BergamotPack {
    dir_name: &'static str,
    // (file name, url, sha256)
    files: [(&'static str, &'static str, &'static str); 2],
    bytes: u64,
}

fn bergamot_pack(direction: Direction) -> BergamotPack {
    // Mozilla Remote Settings attachments, pinned locations + hashes.
    match direction {
        Direction::EnFa => BergamotPack {
            dir_name: "bergamot-en-fa",
            files: [
                ("model.bin", "https://firefox-settings-attachments.cdn.mozilla.net/main-workspace/translations-models/8e412aee-68b4-46cd-aa00-1e7357db24c1.bin", "456ad3952bcc59d208c76baba4dcef340ee4239416bd760d6fec27f9a16228f8"),
                ("vocab.spm", "https://firefox-settings-attachments.cdn.mozilla.net/main-workspace/translations-models/203a10f4-6885-49c2-89e3-e7a4f3e3e738.spm", "6435d3d9d766159fe192ab90892540b438ad7adb7ab4ea4049f68d0b4cdea3bd"),
            ],
            bytes: 17_984_184,
        },
        Direction::FaEn => BergamotPack {
            dir_name: "bergamot-fa-en",
            files: [
                ("model.bin", "https://firefox-settings-attachments.cdn.mozilla.net/main-workspace/translations-models/f4aff749-de66-43df-864e-0593eb932a5a.bin", "aa326306c177e11129de5bfeba518abc499c0b6005492766748a9c9ea6f4c712"),
                ("vocab.spm", "https://firefox-settings-attachments.cdn.mozilla.net/main-workspace/translations-models/b6d1420e-9622-4f1f-8997-6731d8a9fd73.spm", "bf36943053883d6c0fc98c2985f676a0a37042e796bad0e3df0a813d9d5393f4"),
            ],
            bytes: 17_984_204,
        },
    }
}

const ORT_ZIP_URL: &str =
    "https://github.com/microsoft/onnxruntime/releases/download/v1.22.0/onnxruntime-win-x64-1.22.0.zip";
const ORT_ZIP_SHA: &str = "174c616efc0271194488642a72f1a514e01487da4dfe84c49296d66e40ebe0da";
const ORT_DLL_SHA: &str = "579b636403983254346a5c1d80bd28f1519cd1e284cd204f8d4ff41f8d711559";
const ORT_ZIP_BYTES: u64 = 73_000_000;

pub fn model_dir_for(choice: TranslationModel, direction: Direction) -> PathBuf {
    let dir_name = match choice {
        TranslationModel::Bergamot => bergamot_pack(direction).dir_name,
        TranslationModel::Opus => pack(direction).dir_name,
    };
    paths::app_data_dir_resolved().join("models").join(dir_name)
}
fn ort_dll() -> PathBuf {
    paths::app_data_dir_resolved()
        .join("models")
        .join("onnxruntime.dll")
}

pub fn model_ready_for(choice: TranslationModel, direction: Direction) -> bool {
    let dir = model_dir_for(choice, direction);
    match choice {
        TranslationModel::Bergamot => bergamot_pack(direction)
            .files
            .iter()
            .all(|(name, _, _)| dir.join(name).is_file()),
        TranslationModel::Opus => {
            pack(direction)
                .files
                .iter()
                .all(|(name, _)| dir.join(name).is_file())
                && ort_dll().is_file()
        }
    }
}

/// Extract one deflated entry from a zip file (local headers only).
fn extract_zip_entry(zip: &Path, entry_suffix: &str, dest: &Path) -> Result<(), String> {
    use std::io::Read;
    let data = std::fs::read(zip).map_err(|e| e.to_string())?;
    let mut pos = 0usize;
    while pos + 30 <= data.len() && &data[pos..pos + 4] == b"PK\x03\x04" {
        let method = u16::from_le_bytes([data[pos + 8], data[pos + 9]]);
        let comp_len = u32::from_le_bytes(data[pos + 18..pos + 22].try_into().unwrap()) as usize;
        let name_len = u16::from_le_bytes([data[pos + 26], data[pos + 27]]) as usize;
        let extra_len = u16::from_le_bytes([data[pos + 28], data[pos + 29]]) as usize;
        let name_start = pos + 30;
        let name = String::from_utf8_lossy(&data[name_start..name_start + name_len]).to_string();
        let body_start = name_start + name_len + extra_len;
        if name.ends_with(entry_suffix) {
            let body = &data[body_start..body_start + comp_len];
            let out = if method == 0 {
                body.to_vec()
            } else if method == 8 {
                let mut v = Vec::new();
                flate2::read::DeflateDecoder::new(body)
                    .read_to_end(&mut v)
                    .map_err(|e| e.to_string())?;
                v
            } else {
                return Err(format!("zip method {method}"));
            };
            std::fs::write(dest, out).map_err(|e| e.to_string())?;
            return Ok(());
        }
        pos = body_start + comp_len;
    }
    Err(format!("{entry_suffix} not in zip"))
}

fn ensure_ort(cancel: &AtomicBool, progress: &mut impl FnMut(u64, u64)) -> Result<(), String> {
    let dll = ort_dll();
    if dll.is_file() && compute_file_sha256(&dll).is_ok_and(|h| h == ORT_DLL_SHA) {
        return Ok(());
    }
    if let Some(parent) = dll.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let zip = dll.with_extension("zip.part");
    download_file_with_progress(ORT_ZIP_URL, &zip, cancel, |rx, _| {
        progress(rx.min(ORT_ZIP_BYTES), ORT_ZIP_BYTES)
    })?;
    if compute_file_sha256(&zip)? != ORT_ZIP_SHA {
        let _ = std::fs::remove_file(&zip);
        return Err("ONNX Runtime download failed SHA-256 check".into());
    }
    extract_zip_entry(&zip, "lib/onnxruntime.dll", &dll)?;
    let _ = std::fs::remove_file(&zip);
    if compute_file_sha256(&dll)? != ORT_DLL_SHA {
        return Err("onnxruntime.dll failed SHA-256 check".into());
    }
    Ok(())
}

/// Download any missing model files (resumable at file granularity),
/// verifying SHA-256. `progress(done_bytes, total_bytes)`.
pub fn ensure_model_for(
    choice: TranslationModel,
    direction: Direction,
    cancel: &AtomicBool,
    mut progress: impl FnMut(u64, u64),
) -> Result<PathBuf, String> {
    let dir = model_dir_for(choice, direction);
    std::fs::create_dir_all(&dir).map_err(|e| format!("model dir: {e}"))?;
    // (name, url, sha256)
    let (files, total): (Vec<(&str, String, &str)>, u64) = match choice {
        TranslationModel::Bergamot => {
            let pack = bergamot_pack(direction);
            (
                pack.files
                    .iter()
                    .map(|(n, u, h)| (*n, u.to_string(), *h))
                    .collect(),
                pack.bytes,
            )
        }
        TranslationModel::Opus => {
            ensure_ort(cancel, &mut progress)?;
            let pack = pack(direction);
            (
                pack.files
                    .iter()
                    .map(|(n, h)| (*n, format!("{}/{n}", pack.base), *h))
                    .collect(),
                pack.bytes,
            )
        }
    };
    let mut done: u64 = files
        .iter()
        .map(|(n, _, _)| std::fs::metadata(dir.join(n)).map(|m| m.len()).unwrap_or(0))
        .sum();
    progress(done.min(total), total);
    for (name, url, sha) in &files {
        let dest = dir.join(name);
        if dest.is_file() && compute_file_sha256(&dest).is_ok_and(|h| h == *sha) {
            continue;
        }
        let part = dir.join(format!("{name}.part"));
        let base_done = done;
        download_file_with_progress(url, &part, cancel, |rx, _| {
            progress((base_done + rx).min(total), total);
        })?;
        if compute_file_sha256(&part)? != *sha {
            let _ = std::fs::remove_file(&part);
            return Err(format!("translation model {name} failed SHA-256 check"));
        }
        std::fs::rename(&part, &dest).map_err(|e| format!("model install: {e}"))?;
        done += std::fs::metadata(&dest).map(|m| m.len()).unwrap_or(0);
        progress(done.min(total), total);
    }
    Ok(dir)
}

#[cfg(target_os = "windows")]
pub(crate) struct OpusTranslator {
    encoder: ort::session::Session,
    decoder: ort::session::Session,
    source: sentencepiece_rs::SentencePieceProcessor,
    target: sentencepiece_rs::SentencePieceProcessor,
    vocab: HashMap<String, i64>,
    inv_vocab: HashMap<i64, String>,
    pack: Pack,
}

#[cfg(target_os = "windows")]
impl OpusTranslator {
    fn load_for(direction: Direction) -> Result<Self, String> {
        let dir_owned = model_dir_for(TranslationModel::Opus, direction);
        let dir = &dir_owned;
        static ORT_INIT: std::sync::Once = std::sync::Once::new();
        ORT_INIT.call_once(|| {
            let _ = ort::init_from(ort_dll().to_string_lossy().into_owned()).commit();
        });
        let vocab_raw = std::fs::read_to_string(dir.join("vocab.json"))
            .map_err(|e| format!("vocab: {e}"))?;
        let vocab: HashMap<String, i64> =
            serde_json::from_str(&vocab_raw).map_err(|e| format!("vocab: {e}"))?;
        let inv_vocab = vocab.iter().map(|(k, v)| (*v, k.clone())).collect();
        let load = |name: &str| {
            ort::session::Session::builder()
                .map_err(|e| e.to_string())?
                .with_intra_threads(2)
                .map_err(|e| e.to_string())?
                .commit_from_file(dir.join(name))
                .map_err(|e| format!("{name}: {e}"))
        };
        Ok(Self {
            encoder: load("encoder_model.int8.onnx")?,
            decoder: load("decoder_model_merged.int8.onnx")?,
            source: sentencepiece_rs::SentencePieceProcessor::open(dir.join("source.spm"))
                .map_err(|e| format!("source.spm: {e}"))?,
            target: sentencepiece_rs::SentencePieceProcessor::open(dir.join("target.spm"))
                .map_err(|e| format!("target.spm: {e}"))?,
            vocab,
            inv_vocab,
            pack: pack(direction),
        })
    }

    fn translate(&mut self, text: &str) -> Result<String, String> {
        let text = text.trim();
        if text.is_empty() {
            return Ok(String::new());
        }
        let pieces = self.source.encode(text).map_err(|e| e.to_string())?;
        let mut ids: Vec<i64> = vec![self.pack.target_token];
        ids.extend(
            pieces
                .iter()
                .map(|p| self.vocab.get(p).copied().unwrap_or(self.pack.unk)),
        );
        ids.push(self.pack.eos);
        let n = ids.len();
        let enc_out = self
            .encoder
            .run(ort::inputs![
                "input_ids" => ort::value::Tensor::<i64>::from_array(([1, n], ids))
                    .map_err(|e| e.to_string())?,
                "attention_mask" => ort::value::Tensor::<i64>::from_array(([1, n], vec![1i64; n]))
                    .map_err(|e| e.to_string())?,
            ])
            .map_err(|e| e.to_string())?;
        let (shape, hidden) = enc_out["last_hidden_state"]
            .try_extract_tensor::<f32>()
            .map_err(|e| e.to_string())?;
        let hidden: Vec<f32> = hidden.to_vec();
        let hidden_shape: Vec<usize> = shape.iter().map(|d| *d as usize).collect();
        drop(enc_out);

        // Greedy decode with KV cache (merged decoder graph).
        let mut past: HashMap<String, (Vec<usize>, Vec<f32>)> = HashMap::new();
        let mut last = self.pack.pad;
        let mut out_ids: Vec<i64> = Vec::new();
        for step in 0..96 {
            let mut inputs: Vec<(std::borrow::Cow<'_, str>, ort::session::SessionInputValue<'_>)> =
                Vec::new();
            inputs.push((
                "encoder_attention_mask".into(),
                ort::value::Tensor::<i64>::from_array(([1, n], vec![1i64; n]))
                    .map_err(|e| e.to_string())?
                    .into(),
            ));
            inputs.push((
                "input_ids".into(),
                ort::value::Tensor::<i64>::from_array(([1, 1], vec![last]))
                    .map_err(|e| e.to_string())?
                    .into(),
            ));
            inputs.push((
                "encoder_hidden_states".into(),
                ort::value::Tensor::<f32>::from_array((hidden_shape.clone(), hidden.clone()))
                    .map_err(|e| e.to_string())?
                    .into(),
            ));
            for layer in 0..6 {
                for kind in ["decoder", "encoder"] {
                    for kv in ["key", "value"] {
                        let name = format!("past_key_values.{layer}.{kind}.{kv}");
                        let (shape, data) = past
                            .get(&name)
                            .cloned()
                            .unwrap_or_else(|| (vec![1, 16, 0, 64], Vec::new()));
                        inputs.push((
                            name.into(),
                            ort::value::Tensor::<f32>::from_array((shape, data))
                                .map_err(|e| e.to_string())?
                                .into(),
                        ));
                    }
                }
            }
            inputs.push((
                "use_cache_branch".into(),
                ort::value::Tensor::<bool>::from_array(([1], vec![step > 0]))
                    .map_err(|e| e.to_string())?
                    .into(),
            ));
            let outputs = self.decoder.run(inputs).map_err(|e| e.to_string())?;
            let (_, logits) = outputs["logits"]
                .try_extract_tensor::<f32>()
                .map_err(|e| e.to_string())?;
            let vocab_len = logits.len();
            let mut best = 0usize;
            let mut best_v = f32::NEG_INFINITY;
            for (i, v) in logits.iter().enumerate() {
                if i as i64 != self.pack.pad && *v > best_v {
                    best_v = *v;
                    best = i;
                }
            }
            let _ = vocab_len;
            for layer in 0..6 {
                for kind in ["decoder", "encoder"] {
                    for kv in ["key", "value"] {
                        // Cross-attention pasts are computed once (step 0).
                        if kind == "encoder" && step > 0 {
                            continue;
                        }
                        let present = format!("present.{layer}.{kind}.{kv}");
                        let (shape, data) = outputs[present.as_str()]
                            .try_extract_tensor::<f32>()
                            .map_err(|e| e.to_string())?;
                        past.insert(
                            format!("past_key_values.{layer}.{kind}.{kv}"),
                            (
                                shape.iter().map(|d| *d as usize).collect(),
                                data.to_vec(),
                            ),
                        );
                    }
                }
            }
            last = best as i64;
            if last == self.pack.eos {
                break;
            }
            out_ids.push(last);
        }
        let pieces: Vec<String> = out_ids
            .iter()
            .filter_map(|id| self.inv_vocab.get(id).cloned())
            .filter(|p| !p.starts_with(">>"))
            .collect();
        self.target
            .decode_pieces(&pieces)
            .map(|s| s.trim().to_string())
            .map_err(|e| e.to_string())
    }
}

pub(crate) enum Translator {
    Bergamot(Bergamot),
    #[cfg(target_os = "windows")]
    Opus(Box<OpusTranslator>),
}

impl Translator {
    pub fn load_for(choice: TranslationModel, direction: Direction) -> Result<Self, String> {
        match choice {
            TranslationModel::Bergamot => {
                let dir = model_dir_for(choice, direction);
                Ok(Translator::Bergamot(Bergamot::load(
                    &dir.join("model.bin"),
                    &dir.join("vocab.spm"),
                )?))
            }
            TranslationModel::Opus => {
                #[cfg(target_os = "windows")]
                {
                    Ok(Translator::Opus(Box::new(OpusTranslator::load_for(
                        direction,
                    )?)))
                }
                #[cfg(not(target_os = "windows"))]
                {
                    let _ = direction;
                    Err("OPUS quality model is available on Windows".into())
                }
            }
        }
    }

    pub fn translate(&mut self, text: &str) -> Result<String, String> {
        match self {
            Translator::Bergamot(b) => b.translate(text),
            #[cfg(target_os = "windows")]
            Translator::Opus(o) => o.translate(text),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn model_files_have_pinned_hashes() {
        assert_eq!(pack(Direction::EnFa).files.len(), 5);
        for (_, sha) in pack(Direction::FaEn).files {
            assert_eq!(sha.len(), 64);
            assert!(sha.bytes().all(|b| b.is_ascii_hexdigit()));
        }
        for dir in [Direction::EnFa, Direction::FaEn] {
            let pack = bergamot_pack(dir);
            assert!(pack.bytes < 20_000_000);
            for (_, url, sha) in pack.files {
                assert!(url.starts_with("https://firefox-settings-attachments.cdn.mozilla.net/"));
                assert_eq!(sha.len(), 64);
            }
        }
    }
}
