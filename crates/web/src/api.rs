use geode_shared::*;
use gloo_net::http::Request;
use serde::de::DeserializeOwned;
use serde::Serialize;

pub fn get_token() -> Option<String> {
    let win = web_sys::window()?;
    if let Some(t) = win.local_storage().ok().flatten().and_then(|s| s.get_item("geode_token").ok().flatten()).filter(|s| !s.is_empty()) {
        return Some(t);
    }
    win.session_storage().ok().flatten().and_then(|s| s.get_item("geode_token").ok().flatten()).filter(|s| !s.is_empty())
}

pub fn set_token(tok: Option<&str>) {
    set_token_remember(tok, true);
}

pub fn set_token_remember(tok: Option<&str>, remember: bool) {
    let Some(win) = web_sys::window() else { return; };
    let ls = win.local_storage().ok().flatten();
    let ss = win.session_storage().ok().flatten();
    match tok {
        Some(t) if remember => {
            if let Some(s) = ls { let _ = s.set_item("geode_token", t); }
            if let Some(s) = ss { let _ = s.remove_item("geode_token"); }
        }
        Some(t) => {
            if let Some(s) = ls { let _ = s.remove_item("geode_token"); }
            if let Some(s) = ss { let _ = s.set_item("geode_token", t); }
        }
        None => {
            if let Some(s) = ls { let _ = s.remove_item("geode_token"); }
            if let Some(s) = ss { let _ = s.remove_item("geode_token"); }
        }
    }
}

async fn parse_resp<T: DeserializeOwned>(resp: gloo_net::http::Response) -> Result<T, String> {
    if resp.ok() {
        resp.json::<T>().await.map_err(|e| e.to_string())
    } else {
        let text = resp.text().await.unwrap_or_default();
        let msg = serde_json::from_str::<serde_json::Value>(&text)
            .ok()
            .and_then(|v| v["error"].as_str().map(str::to_string))
            .unwrap_or_else(|| if text.is_empty() { format!("HTTP {}", resp.status()) } else { text });
        Err(msg)
    }
}

fn with_auth(b: gloo_net::http::RequestBuilder) -> gloo_net::http::RequestBuilder {
    match get_token() {
        Some(t) => b.header("Authorization", &format!("Bearer {t}")),
        None => b,
    }
}

pub async fn get_json<T: DeserializeOwned>(url: &str) -> Result<T, String> {
    let resp = with_auth(Request::get(url)).send().await.map_err(|e| e.to_string())?;
    parse_resp(resp).await
}

pub async fn post_json<B: Serialize, T: DeserializeOwned>(url: &str, body: &B) -> Result<T, String> {
    let resp = with_auth(Request::post(url))
        .json(body).map_err(|e| e.to_string())?
        .send().await.map_err(|e| e.to_string())?;
    parse_resp(resp).await
}

pub async fn post_empty<T: DeserializeOwned>(url: &str) -> Result<T, String> {
    let resp = with_auth(Request::post(url)).send().await.map_err(|e| e.to_string())?;
    parse_resp(resp).await
}

pub async fn patch_json<B: Serialize, T: DeserializeOwned>(url: &str, body: &B) -> Result<T, String> {
    let resp = with_auth(Request::patch(url))
        .json(body).map_err(|e| e.to_string())?
        .send().await.map_err(|e| e.to_string())?;
    parse_resp(resp).await
}

pub async fn put_json<B: Serialize, T: DeserializeOwned>(url: &str, body: &B) -> Result<T, String> {
    let resp = with_auth(Request::put(url))
        .json(body).map_err(|e| e.to_string())?
        .send().await.map_err(|e| e.to_string())?;
    parse_resp(resp).await
}

pub async fn delete_json<T: DeserializeOwned>(url: &str) -> Result<T, String> {
    let resp = with_auth(Request::delete(url)).send().await.map_err(|e| e.to_string())?;
    parse_resp(resp).await
}

pub async fn get_bytes(url: &str) -> Result<Vec<u8>, String> {
    let resp = with_auth(Request::get(url)).send().await.map_err(|e| e.to_string())?;
    if !resp.ok() {
        return Err(format!("HTTP {}", resp.status()));
    }
    resp.binary().await.map_err(|e| e.to_string())
}

pub async fn put_bytes(url: &str, bytes: &[u8]) -> Result<FileNode, String> {
    let arr = js_sys::Uint8Array::from(bytes);
    let resp = with_auth(Request::put(url))
        .header("Content-Type", "application/octet-stream")
        .body(arr)
        .map_err(|e| e.to_string())?
        .send()
        .await
        .map_err(|e| e.to_string())?;
    parse_resp(resp).await
}

pub async fn post_bytes(url: &str, bytes: &[u8]) -> Result<FileNode, String> {
    let arr = js_sys::Uint8Array::from(bytes);
    let resp = with_auth(Request::post(url))
        .header("Content-Type", "application/octet-stream")
        .body(arr)
        .map_err(|e| e.to_string())?
        .send()
        .await
        .map_err(|e| e.to_string())?;
    parse_resp(resp).await
}

pub async fn upload_file_chunked(
    file: web_sys::File,
    parent_id: Option<String>,
    drive_id: Option<String>,
    on_progress: impl Fn(f64),
) -> Result<FileNode, String> {
    let total = file.size() as u64;
    let init_req = UploadInitReq {
        filename: file.name(),
        mime: Some(file.type_()).filter(|s| !s.is_empty()),
        total_size: total,
        parent_id,
        drive_id,
    };
    let init: UploadInitResp = post_json("/api/uploads/init", &init_req).await?;
    let chunk_size = init.chunk_size.max(1024 * 1024) as f64;
    let total_f = total as f64;
    if total == 0 {
        let blob: web_sys::Blob = file.into();
        let resp = with_auth(Request::put(&format!("/api/uploads/{}/chunk?index=0", init.upload_id)))
            .body(blob).map_err(|e| e.to_string())?
            .send().await.map_err(|e| e.to_string())?;
        if !resp.ok() { return Err(format!("Upload failed: HTTP {}", resp.status())); }
        on_progress(1.0);
    } else {
        let mut offset = 0.0;
        let mut idx = 0u64;
        while offset < total_f {
            let end = (offset + chunk_size).min(total_f);
            let slice = file.slice_with_f64_and_f64(offset, end).map_err(|_| "slice failed".to_string())?;
            let resp = with_auth(Request::put(&format!("/api/uploads/{}/chunk?index={idx}", init.upload_id)))
                .body(slice).map_err(|e| e.to_string())?
                .send().await.map_err(|e| e.to_string())?;
            if !resp.ok() { return Err(format!("Chunk {idx} failed: HTTP {}", resp.status())); }
            offset = end;
            idx += 1;
            on_progress((offset / total_f).min(1.0));
        }
    }
    post_empty(&format!("/api/uploads/{}/complete", init.upload_id)).await
}

pub fn format_ts(ts: i64) -> String {
    let d = js_sys::Date::new(&wasm_bindgen::JsValue::from_f64((ts as f64) * 1000.0));
    d.to_locale_date_string("en-US", &wasm_bindgen::JsValue::UNDEFINED)
        .as_string()
        .unwrap_or_else(|| ts.to_string())
}

pub fn copy_to_clipboard(text: &str) {
    if let Some(w) = web_sys::window() {
        let _ = w.navigator().clipboard().write_text(text);
    }
}

pub fn toggle_theme() {
    let Some(doc) = web_sys::window().and_then(|w| w.document()) else { return; };
    let Some(root) = doc.document_element() else { return; };
    let cur = root.get_attribute("data-theme").unwrap_or_default();
    let prefers_dark = web_sys::window()
        .and_then(|w| w.match_media("(prefers-color-scheme: dark)").ok().flatten())
        .is_some_and(|m| m.matches());
    let next = if cur == "dark" || (cur.is_empty() && prefers_dark) { "light" } else { "dark" };
    let _ = root.set_attribute("data-theme", next);
    if let Ok(Some(meta)) = doc.query_selector("meta[name=\"color-scheme\"]") {
        let _ = meta.set_attribute("content", next);
    }
    if let Some(s) = web_sys::window().and_then(|w| w.local_storage().ok().flatten()) {
        let _ = s.set_item("geode_theme", next);
    }
}
