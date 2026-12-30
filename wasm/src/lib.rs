// SPDX-License-Identifier: LicenseRef-MITNC-1.1
// Rights-Reserved: TDM reserved under EU 2019/790 Art. 4(3), subject to LICENSE
//! WebAssembly binding for the standalone Tiny54 model.
//!
//! The model artifact is embedded at compile time, so the resulting `.wasm`
//! works in a browser without fetching separate model files.

use js_sys::{Array, Object, Reflect};
use lang_visor::{Detection, LanguageDetector};
use wasm_bindgen::prelude::*;

const TINY54_MODEL: &[u8] =
    include_bytes!("../../artifacts/variants/tiny54/model.trz1");

fn detection_to_js(d: &Detection) -> JsValue {
    let obj = Object::new();
    let _ = Reflect::set(
        &obj,
        &JsValue::from_str("language"),
        &JsValue::from_str(d.language),
    );
    let _ = Reflect::set(
        &obj,
        &JsValue::from_str("score"),
        &JsValue::from_f64(d.score as f64),
    );
    let _ = Reflect::set(
        &obj,
        &JsValue::from_str("confidence"),
        &JsValue::from_f64(d.confidence as f64),
    );
    obj.into()
}

#[wasm_bindgen]
pub struct LangVisor {
    inner: LanguageDetector,
}

#[wasm_bindgen]
impl LangVisor {
    /// Load the embedded Tiny54 model (54 languages, ~1 MB artifact).
    #[wasm_bindgen(constructor)]
    pub fn new() -> Result<LangVisor, JsValue> {
        let inner = LanguageDetector::from_tiny_bytes(TINY54_MODEL)
            .map_err(|e| JsValue::from_str(&e))?;
        Ok(Self { inner })
    }

    /// Best language with raw score and softmax confidence, or `null`.
    pub fn detect(&self, text: &str) -> JsValue {
        match self.inner.detect(text) {
            Some(d) => detection_to_js(&d),
            None => JsValue::NULL,
        }
    }

    /// Fast argmax-only path; returns an ISO 639-1 code or `null`.
    pub fn detect_lang(&self, text: &str) -> JsValue {
        match self.inner.detect_lang(text) {
            Some(lang) => JsValue::from_str(lang),
            None => JsValue::NULL,
        }
    }

    /// All supported languages sorted by score (descending).
    pub fn detect_all(&self, text: &str) -> JsValue {
        let out = Array::new();
        for d in self.inner.detect_all(text) {
            out.push(&detection_to_js(&d));
        }
        out.into()
    }

    /// Supported ISO 639-1 codes in Tiny54 model order.
    pub fn languages(&self) -> JsValue {
        let out = Array::new();
        for lang in self.inner.languages() {
            out.push(&JsValue::from_str(lang));
        }
        out.into()
    }
}

#[wasm_bindgen]
pub fn variant() -> String {
    "tiny54".to_string()
}

#[wasm_bindgen]
pub fn version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}
