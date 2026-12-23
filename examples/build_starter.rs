//! Rebuilds `data/bundled/starter.json`, the chapters compiled into the app.
//!
//! Keeps the translations, book lists and chapter selection already in the
//! file and downloads each chapter again, so that the bundle always matches
//! what the parser produces: `cargo run --example build_starter`

use anyhow::Result;
use bible_app::bible_api::HelloAoClient;
use serde_json::{Value, json};

fn main() -> Result<()> {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/data/bundled/starter.json");
    let mut bundle: Value = serde_json::from_str(&std::fs::read_to_string(path)?)?;
    let client = HelloAoClient::new();

    for translation in bundle["translations"].as_array_mut().into_iter().flatten() {
        let id = translation["info"]["id"].as_str().unwrap_or_default().to_string();
        for chapter in translation["chapters"].as_array_mut().into_iter().flatten() {
            let book = chapter["book_id"].as_str().unwrap_or_default().to_string();
            let name = chapter["book_name"].clone();
            let number = chapter["number"].as_u64().unwrap_or(1) as u16;
            let mut fresh = client.chapter(&id, &book, number)?;
            fresh.book_id = book;
            *chapter = json!(fresh);
            chapter["book_name"] = name;
        }
    }
    bundle["note"] = json!(
        "Public domain and CC0 chapters compiled into the app for offline use. \
         Rebuild with: cargo run --example build_starter"
    );
    std::fs::write(path, serde_json::to_string(&bundle)? + "\n")?;
    Ok(())
}
