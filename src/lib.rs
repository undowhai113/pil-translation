//! Core library for Pili (`pili-translator`).
//!
//! Modules are partitioned cleanly so core logic, translation/OCR engines,
//! egui desktop pet UI, and native platform integration compose cleanly.

pub mod app;
pub mod assets;
pub mod config;
pub mod models;
pub mod ocr;
pub mod platform;
pub mod smart_text;
pub mod storage;
pub mod translators;
pub mod tts;
pub mod ui;
