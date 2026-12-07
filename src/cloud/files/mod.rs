//! Sending and receiving files the way the Webex service expects it.
//!
//! SEND (`Req::SendFiles`; only ever on the user's own click):
//!  1. `PUT <conversation url>/space` and `PUT <conversation url>/space/hidden` (answers `{spaceUrl}`)
//!  2. per file: SCR (random AES-256-GCM key, 96-bit iv, aad = ISO time), the file encrypted with it, tag kept in the SCR
//!  3. `POST <spaceUrl>/upload_sessions?transcode=true` `{uploadProtocol:"content-length", fileSize, claimedFileType}`
//!     -> `{uploadUrl, finishUploadUrl, url, fileUploadSizeLimit?}`; over the limit: `DELETE url` and stop
//!  4. `PUT uploadUrl` with the encrypted bytes, no Authorization header (the storage host answers), `x-trans-id`
//!  5. `POST finishUploadUrl?transcode=true` `{fileSize, fileHash}` (sha256 hex of the encrypted bytes) -> `{downloadUrl, ...}`
//!  6. images: a thumbnail (<= 640 x 960) the same way, but into the hidden space, no claimedFileType
//!  7. `POST conversation/content?transcode=true&async=false` (see `GIF_SHARE_PATH`) with the share
//!     activity: object `{objectType:"content", contentCategory, displayName?, content?, mentions?, files:{items:[{objectType:"file",
//!     displayName (JWE), fileSize, mimeType, url, scr (JWE of the SCR), encryptionKeyUrl, width?, height?, image?{width,height,url,scr}}]}}`.
//!     `encryptionKeyUrl` is set per file item, as in received shares.
//!
//! RECEIVE (`Req::DownloadFile`): the file's `scr` (JWE, kms key of the file / activity) -> SCR -> `POST https://<files host>/v1/download/endpoints`
//! `{endpoints:[loc]}` -> signed URL -> GET -> AES-256-GCM open, as `images.rs` does it for thumbnails.
//! Giphy shares point at Giphy's public CDN: plain GET, nothing to decrypt.
use super::*;
use crate::app::files::{self as shared, Phase, Then};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

/// Largest thumbnail size in px (width / height).
pub const THUMB_MAX_W: u32 = 640;
pub const THUMB_MAX_H: u32 = 960;
/// Query of the initialize and finalize phases.
const TRANSCODE: &str = "transcode=true";

/// What is needed to fetch one attachment again: its file `scr` (JWE), the key that opens it, name / type / size.
#[derive(Clone, Debug, Default)]
#[allow(dead_code)] // `name`: kept with the descriptor (diagnostics never log it)
pub(super) struct FileDesc { pub name: String, pub mime: String, pub size: u64, pub scr: String, pub key_url: String }

static DESCS: Mutex<Option<HashMap<String, FileDesc>>> = Mutex::new(None);
static SPACE_URLS: Mutex<Option<HashMap<String, String>>> = Mutex::new(None);

pub(super) fn remember(key: &str, d: FileDesc) { DESCS.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).insert(key.to_string(), d); }
fn desc(key: &str) -> Option<FileDesc> { DESCS.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|m| m.get(key).cloned()) }

/// A fresh SCR: 256-bit key, 96-bit iv, aad = the creation time as ISO string, enc A256GCM.
pub(super) struct NewScr { pub key: [u8; 32], pub iv: [u8; 12], pub aad: String }
impl NewScr {
    pub fn new(aad: &str) -> Self {
        use rand::RngCore;
        let (mut key, mut iv) = ([0u8; 32], [0u8; 12]);
        rand::thread_rng().fill_bytes(&mut key);
        rand::thread_rng().fill_bytes(&mut iv);
        NewScr { key, iv, aad: aad.to_string() }
    }
    /// AES-256-GCM over the whole file with the aad; the ciphertext is uploaded without the tag, the tag goes
    /// into the SCR. Encrypts in place, returns the tag.
    pub fn seal(&self, data: &mut [u8]) -> Result<Vec<u8>, String> {
        use aes_gcm::aead::{AeadInPlace, KeyInit};
        let c = aes_gcm::Aes256Gcm::new_from_slice(&self.key).map_err(|e| e.to_string())?;
        let tag = c.encrypt_in_place_detached(aes_gcm::Nonce::from_slice(&self.iv), self.aad.as_bytes(), data).map_err(|e| e.to_string())?;
        Ok(tag.to_vec())
    }
    /// SCR JSON in key order: enc, key, iv, aad, loc, tag (base64url without padding).
    pub fn json(&self, loc: &str, tag: &[u8]) -> Value {
        json!({"enc": "A256GCM", "key": jose::b64(&self.key), "iv": jose::b64(&self.iv), "aad": self.aad, "loc": loc, "tag": jose::b64(tag)})
    }
}

/// Initialize body (`uploadProtocol` + size, and the claimed file type for real files).
pub(super) fn init_body(size: u64, claimed: Option<&str>) -> Value {
    let mut b = json!({"uploadProtocol": "content-length", "fileSize": size});
    if let Some(c) = claimed.filter(|c| !c.is_empty()) { b["claimedFileType"] = json!(c); }
    b
}
/// Finalize body.
pub(super) fn finish_body(size: u64, hash: &str) -> Value { json!({"fileSize": size, "fileHash": hash}) }
/// The claimed file type: the name from its last '.' (the whole name when there is no dot).
pub(super) fn claimed_type(name: &str) -> String { name.rfind('.').map_or(name.to_string(), |i| name[i..].to_string()) }
fn with_query(url: &str, q: &str) -> String { format!("{url}{}{q}", if url.contains('?') { '&' } else { '?' }) }
fn sha256_hex(b: &[u8]) -> String { use sha2::Digest; sha2::Sha256::digest(b).iter().map(|x| format!("{x:02x}")).collect() }

/// "images" / "videos" when every file is of that kind, else "documents".
pub(super) fn content_category(mimes: &[String]) -> &'static str {
    let first = mimes.first().map(|m| m.split('/').next().unwrap_or("")).unwrap_or("");
    if mimes.iter().any(|m| m.is_empty()) || !(first == "image" || first == "video") || mimes.iter().any(|m| m.split('/').next() != Some(first)) { return "documents"; }
    if first == "image" { "images" } else { "videos" }
}

/// One uploaded file as it goes into the share (already encrypted strings).
pub(super) struct Item { pub name_enc: String, pub size: u64, pub mime: String, pub url: String, pub scr_enc: String, pub dims: Option<(u32, u32)>, pub thumb: Option<(u32, u32, String, String)> }

pub(super) fn file_item(key_url: &str, it: &Item) -> Value {
    let mut f = json!({"objectType": "file", "displayName": it.name_enc, "fileSize": it.size, "mimeType": it.mime, "url": it.url, "scr": it.scr_enc, "encryptionKeyUrl": key_url});
    if let Some((w, h)) = it.dims { f["width"] = json!(w); f["height"] = json!(h); }
    if let Some((w, h, url, scr)) = &it.thumb { f["image"] = json!({"width": w, "height": h, "url": url, "scr": scr}); }
    f
}

/// The share activity: `text` is the composer's text as a `comment_object` (displayName / content /
/// mentions, already encrypted) or None; `parent` = thread root for a reply.
pub(super) fn share_body(key_url: &str, text: Option<Value>, items: Vec<Value>, mimes: &[String], parent: Option<&str>) -> Value {
    let mut object = json!({"objectType": "content", "contentCategory": content_category(mimes), "files": {"items": items}});
    if let Some(Value::Object(t)) = text { for (k, v) in t { if k != "objectType" { object[k] = v; } } }
    let mut b = json!({"verb": "share", "encryptionKeyUrl": key_url, "object": object});
    if let Some(p) = parent { b["parent"] = json!({"id": p, "type": "reply"}); }
    b
}

/// A thumbnail no larger than 640 x 960 (never enlarged) as PNG, plus both sizes.
/// Returns (png, thumb w, thumb h, file w, file h); None for non-images.
pub(super) fn thumbnail(bytes: &[u8]) -> Option<(Vec<u8>, u32, u32, u32, u32)> {
    let img = image::load_from_memory(bytes).ok()?;
    let (w, h) = (img.width(), img.height());
    let t = if w > THUMB_MAX_W || h > THUMB_MAX_H { img.resize(THUMB_MAX_W, THUMB_MAX_H, image::imageops::FilterType::Triangle) } else { img };
    let mut out = std::io::Cursor::new(Vec::new());
    t.write_to(&mut out, image::ImageFormat::Png).ok()?;
    Some((out.into_inner(), t.width(), t.height(), w, h))
}

/// A request from a worker thread: the bearer token only goes to Webex hosts (`images::token_host`). The error: status (0 =
/// none), the answer's start, and the failure's class (cloud/net.rs).
fn call(agent: &ureq::Agent, token: &str, method: &str, url: &str, body: Option<Value>) -> Result<Value, (u16, String, net::Fail)> {
    if !url.starts_with("https://") { return Err((0, "not https".into(), net::Fail::Rejected(0))); }
    let mut r = agent.request(method, url).set("TrackingID", &format!("CLIENT_{}", jose::uuid()));
    if images::token_host(url) { r = r.set("Authorization", &format!("Bearer {token}")); }
    let resp = match body { Some(b) => r.send_json(b), None => r.call() };
    match resp {
        Ok(r) => Ok(r.into_json::<Value>().unwrap_or(Value::Null)),
        Err(ureq::Error::Status(c, r)) => Err((c, crate::cloud::session::error_body(&r.into_string().unwrap_or_default()), net::of_status(c))),
        Err(e) => { let f = net::classify(&e); if f.dead_connection() { net::dead_connection(f); } Err((0, e.to_string(), f)) }
    }
}

/// Why an upload step failed: the network (the upload waits and starts over, cloud/net.rs) or anything else (the strip says
/// "Failed" at once).
#[derive(Debug, PartialEq)]
enum Up { Net(net::Fail, String), Stop(String) }
impl From<String> for Up { fn from(s: String) -> Self { Up::Stop(s) } }
impl Up {
    /// From a failed request: the network's failures wait, a refusal stops.
    fn of(f: net::Fail, text: String) -> Up { if f.transient() { Up::Net(f, text) } else { Up::Stop(text) } }
    fn text(self) -> String { match self { Up::Net(_, t) | Up::Stop(t) => t } }
}

/// Reads the bytes for the upload PUT and counts them as progress; stops when the user cancels.
struct Counting<'a> { data: &'a [u8], pos: usize, id: String, cancel: Arc<AtomicBool> }
impl Read for Counting<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.cancel.load(Ordering::SeqCst) { return Err(std::io::Error::new(std::io::ErrorKind::Interrupted, "cancelled")); }
        let n = buf.len().min(64 * 1024).min(self.data.len() - self.pos);
        buf[..n].copy_from_slice(&self.data[self.pos..self.pos + n]);
        self.pos += n;
        if n > 0 { shared::upload_add(&self.id, n as u64); }
        Ok(n)
    }
}

/// Phases 3-5 for one blob. Returns the `downloadUrl`. `progress`: count this blob into the upload's progress. Every step may
/// be repeated (a new upload session; one left behind expires), so a network failure anywhere just starts the blob over.
fn upload_blob(agent: &ureq::Agent, token: &str, space_url: &str, cdata: &[u8], claimed: Option<&str>, id: &str, cancel: &Arc<AtomicBool>, progress: bool) -> Result<String, Up> {
    let size = cdata.len() as u64;
    let s = call(agent, token, "POST", &with_query(&format!("{space_url}/upload_sessions"), TRANSCODE), Some(init_body(size, claimed)))
        .map_err(|(c, b, f)| { dbg_conn(&format!("upload session refused: http {c} ({f:?}) {}", crate::cloud::report::failure_log(&b))); Up::of(f, refusal(c, &b)) })?;
    // The service's own limit (MB) wins; over it the session is deleted.
    let limit = s["fileUploadSizeLimit"].as_u64().unwrap_or(shared::DEFAULT_LIMIT_MB) * 1024 * 1024;
    if size > limit {
        if let Some(u) = s["url"].as_str() { let _ = call(agent, token, "DELETE", u, None); }
        return Err(crate::trq!(TOO_LARGE).into_owned().into());
    }
    let (up, fin) = (st(&s, "uploadUrl"), st(&s, "finishUploadUrl"));
    if up.is_empty() { return Err(String::from("Expected a uploadUrl response").into()); }
    if fin.is_empty() { return Err(String::from("Expected a finishUploadUrl response").into()); }
    if !up.starts_with("https://") || !fin.starts_with("https://") { return Err(String::from("upload url is not https").into()); }
    let reader = Counting { data: cdata, pos: 0, id: if progress { id.to_string() } else { String::new() }, cancel: cancel.clone() };
    let put = agent.put(&up).set("Content-Length", &size.to_string()).set("x-trans-id", &jose::uuid()).send(reader);
    if cancel.load(Ordering::SeqCst) { return Err(Up::Stop(CANCELLED.into())); }
    put.map_err(|e| {
        let f = net::classify(&e);
        if f.dead_connection() { net::dead_connection(f); }
        Up::of(f, match e { ureq::Error::Status(c, _) => format!("upload http {c}"), _ => refusal(0, "") })
    })?;
    let done = call(agent, token, "POST", &with_query(&fin, TRANSCODE), Some(finish_body(size, &sha256_hex(cdata)))).map_err(|(c, b, f)| Up::of(f, refusal(c, &b)))?;
    let url = st(&done, "downloadUrl");
    if url.is_empty() { return Err(String::from("There was an error ending the upload session, downloadUrl not found").into()); }
    Ok(url)
}

const CANCELLED: &str = "cancelled";
/// QObject "File too large", translated where it is reported.
const TOO_LARGE: &str = "File too large";
/// The service refusing a file: blocked types come back as 4xx, reported as QObject "Blocked file".
fn refusal(code: u16, body: &str) -> String {
    let b = body.to_lowercase();
    if code == 413 || b.contains("too large") || b.contains("size limit") { crate::trq!(TOO_LARGE).into_owned() }
    else if (400..500).contains(&code) && (b.contains("block") || b.contains("extension") || b.contains("not allowed") || b.contains("type")) { crate::trq!("Blocked file").into_owned() }
    else if code == 0 { crate::trq!("No connection").into_owned() } else { format!("http {code}") }
}

/// Everything a `Req::SendFiles` carries.
#[derive(Clone)]
pub struct SendFiles { pub space: String, pub upload: String, pub files: Vec<PathBuf>, pub text: String, pub markdown: bool, pub mentions: Vec<crate::richtext::MentionRef>, pub parent: Option<String> }

impl Session {
    /// `PUT <conversation url>/space` (or `/space/hidden`) -> `spaceUrl`, cached per conversation.
    fn space_url(&self, conv: &str, hidden: bool) -> Result<String, String> {
        let k = format!("{conv}|{hidden}");
        if let Some(u) = SPACE_URLS.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|m| m.get(&k).cloned()) { return Ok(u); }
        let url = self.url("conversation", &format!("/conversations/{conv}/space{}", if hidden { "/hidden" } else { "" }));
        let v = self.http("PUT", &url, None)?;
        let u = st(&v, "spaceUrl");
        if u.is_empty() { return Err("Expected a spaceUrl response".into()); }
        SPACE_URLS.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).insert(k, u.clone());
        Ok(u)
    }

    /// `Req::SendFiles`: key, space urls and the text are prepared here; the uploads and the share run on their own thread so the
    /// job loop keeps serving the UI. Progress / result go to `crate::app::files` (the composer's upload strip shows them).
    pub(super) fn send_files(&mut self, r: SendFiles) -> Result<(), String> {
        let fail = |e: String| { shared::upload_phase(&r.upload, Phase::Failed(e.clone())); e };
        let Some(cancel) = shared::upload_cancel_flag(&r.upload) else { return Ok(()) };
        if cancel.load(Ordering::SeqCst) { return Ok(()); }
        let key_url = self.key_url(&r.space).map_err(fail)?;
        let key = self.key(&key_url).map_err(fail)?;
        let images = r.files.iter().any(|p| { let n = p.to_string_lossy().to_lowercase(); [".png", ".jpg", ".jpeg", ".gif", ".bmp", ".webp"].iter().any(|e| n.ends_with(e)) });
        let space_url = self.space_url(&r.space, false).map_err(fail)?;
        let hidden = if images { Some(self.space_url(&r.space, true).map_err(fail)?) } else { None };
        // The text goes into the share object exactly like a posted comment (displayName / content / mentions).
        let text = if r.text.trim().is_empty() { None } else {
            let resolved: Vec<crate::richtext::MentionRef> = r.mentions.iter().filter_map(|m| if m.all { Some(m.clone()) } else { self.person_uuid_pub(&m.id).map(|u| crate::richtext::MentionRef { id: u, ..m.clone() }) }).collect();
            let rendered = crate::richtext::render(&r.text, r.markdown, &resolved);
            Some(activities::comment_object(&rendered, &r.text, &mut |t| jose::encrypt_dir(&key, &key_url, t.as_bytes())).map_err(fail)?)
        };
        let jobs = self.calls.jobs.clone();
        let mut run = Run { agent: self.agent.clone(), token: self.token.clone(), user: self.user.clone(), target: self.url("conversation", activities::GIF_SHARE_PATH),
            check: self.url("conversation", &activities::newest_query(&r.space, keepalive_now())), temp: jose::uuid(),
            key, key_url, space_url, hidden, text, cancel: cancel.clone(), uploaded: None, unsure: false, req: r };
        std::thread::spawn(move || {
            // The network gone (or a dead connection): the strip says "Waiting for connection…", and the upload starts over
            // when the network is back or the wait is over; only after `net::GIVE_UP` does it fail.
            let (mut tries, mut first_fail) = (0u32, None::<Instant>);
            let res = loop {
                match run.attempt() {
                    Err(Up::Net(f, why)) if !cancel.load(Ordering::SeqCst) && first_fail.get_or_insert_with(Instant::now).elapsed() < net::GIVE_UP => {
                        dbg_conn(&format!("file upload waits for the network ({f:?}, attempt {}): {}", tries + 1, crate::cloud::report::failure_log(&why)));
                        if run.uploaded.is_none() { shared::upload_restart(&run.req.upload); }
                        shared::upload_phase(&run.req.upload, Phase::Waiting);
                        if !net::wait_for_network(&cancel, tries) { break Err(Up::Stop(CANCELLED.into())) }
                        tries += 1;
                        run.agent = net::session_agent(); // a new pool after a network change
                    }
                    r => break r,
                }
            };
            let id = run.req.upload.clone();
            match res {
                Ok(()) => { shared::upload_phase(&id, Phase::Done); if let Some(tx) = jobs { let _ = tx.send(Job::Ui(Req::Messages(run.req.space.clone()))); } }
                Err(_) if cancel.load(Ordering::SeqCst) => shared::upload_phase(&id, Phase::Cancelled),
                Err(e) => {
                    let e = e.text();
                    if e == CANCELLED { shared::upload_phase(&id, Phase::Cancelled); return }
                    dbg_conn(&format!("file upload failed: {}", crate::cloud::report::failure_log(&e)));
                    shared::upload_phase(&id, Phase::Failed(e))
                }
            }
        });
        Ok(())
    }

    fn person_uuid_pub(&self, id: &str) -> Option<String> {
        if id.len() == 36 && id.matches('-').count() == 4 { return Some(id.to_string()); }
        self.uuids.get(id).cloned().or_else(|| (id.eq_ignore_ascii_case(&self.my_email) && !self.user.is_empty()).then(|| self.user.clone()))
    }

    /// `Req::DownloadFile`: opens the file's scr here (needs the key service), downloads + decrypts on its own thread, writes
    /// `path` (via `path.part`), then opens it / shows it in its folder when asked.
    pub(super) fn download_file(&mut self, key: &str, path: &Path, then: Then) -> Result<(), String> {
        let fail = |e: String| { shared::download_phase(key, Phase::Failed(e.clone())); e };
        let d = desc(key).ok_or_else(|| fail(crate::trq!("File not found").into_owned()))?;
        let cancel = shared::download(key).map(|x| x.cancel).unwrap_or_default();
        let kid = Some(st(&jose::header(&d.scr), "kid")).filter(|k| !k.is_empty()).unwrap_or(d.key_url.clone());
        let plain = self.key(&kid).and_then(|k| jose::decrypt_dir(&k, &d.scr)).map_err(fail)?;
        let scr: Value = serde_json::from_slice(&plain).map_err(|e| fail(e.to_string()))?;
        let (agent, token, key, path) = (self.agent.clone(), self.token.clone(), key.to_string(), path.to_path_buf());
        std::thread::spawn(move || {
            // decrypted into `path.part` as it arrives; renamed only once the tag checked out
            let part = PathBuf::from(format!("{}.part", path.display()));
            let r = fetch_to(&agent, &token, &scr, &key, &cancel, &part).and_then(|()| std::fs::rename(&part, &path).map_err(|e| e.to_string()));
            if r.is_err() { let _ = std::fs::remove_file(&part); }
            match r {
                Ok(()) => { crate::app::files::mark_downloaded(&path); shared::download_phase(&key, Phase::Done); finish(&path, then); }
                Err(_) if cancel.load(Ordering::SeqCst) => shared::download_phase(&key, Phase::Cancelled),
                Err(e) => { dbg_conn(&format!("file download failed: {}", crate::cloud::report::failure_log(&e))); shared::download_phase(&key, Phase::Failed(e)) }
            }
        });
        Ok(())
    }
}

/// What the upload thread carries from one attempt to the next.
struct Run {
    agent: ureq::Agent, token: String, user: String, req: SendFiles, key: Vec<u8>, key_url: String, space_url: String, hidden: Option<String>,
    /// The composer's text as the share's comment object (encrypted), or None.
    text: Option<Value>,
    /// The share endpoint, and the conversation's newest page (to look for a share that may have arrived).
    target: String, check: String,
    /// The share's clientTempId: the same in every attempt, so a repeat can find the first one.
    temp: String,
    cancel: Arc<AtomicBool>,
    /// The files' items once they are uploaded: a later attempt only shares them.
    uploaded: Option<(Vec<Value>, Vec<String>)>,
    /// A share POST failed in a way that it may have arrived: the next attempt looks before it sends it again.
    unsure: bool,
}

impl Run {
    /// One attempt: the files (unless an earlier attempt uploaded them), then the share. The share is sent again only when it
    /// surely did not arrive, or the conversation shows no activity with its clientTempId: it never shows twice.
    fn attempt(&mut self) -> Result<(), Up> {
        let (items, mimes) = match self.uploaded.clone() {
            Some(x) => x,
            None => {
                let x = upload_all(&self.agent, &self.token, &self.req, &self.key, &self.key_url, &self.space_url, self.hidden.as_deref(), &self.cancel)?;
                self.uploaded = Some(x.clone());
                x
            }
        };
        if self.cancel.load(Ordering::SeqCst) { return Err(Up::Stop(CANCELLED.into())); }
        shared::upload_phase(&self.req.upload, Phase::Sharing);
        if self.unsure {
            let v = call(&self.agent, &self.token, "GET", &self.check, None).map_err(|(c, b, f)| Up::of(f, refusal(c, &b)))?;
            if shared_already(&v, &self.temp) { dbg_conn("file share: the earlier attempt had arrived, not sent again"); return Ok(()) }
            self.unsure = false;
        }
        let mut body = share_body(&self.key_url, self.text.clone(), items, &mimes, self.req.parent.as_deref());
        body["target"] = json!({"id": self.req.space, "objectType": "conversation"});
        body["clientTempId"] = json!(self.temp);
        body["objectType"] = json!("activity");
        body["actor"] = json!({"objectType": "person", "id": self.user});
        match call(&self.agent, &self.token, "POST", &self.target, Some(body)) {
            Ok(_) => Ok(()),
            Err((c, b, f)) => {
                dbg_conn(&format!("file share rejected: http {c} ({f:?}) {}", crate::cloud::report::failure_log(&b)));
                if f.transient() && !f.unsent() { self.unsure = true; }
                Err(Up::of(f, refusal(c, &b)))
            }
        }
    }
}

/// Whether a page of activities holds the one sent with `temp` as its clientTempId.
fn shared_already(page: &Value, temp: &str) -> bool {
    !temp.is_empty() && page["items"].as_array().is_some_and(|a| a.iter().any(|x| x["clientTempId"].as_str() == Some(temp)))
}

/// After a download: "Open" / "Show in folder".
pub(crate) fn finish(path: &Path, then: Then) {
    match then { Then::Open => shared::open_file(path), Then::ShowInFolder => shared::show_in_folder(path), Then::Nothing | Then::Play => {} }
}

/// Uploads every file (and the thumbnails of images); returns the file items (encrypted) and their mime types.
fn upload_all(agent: &ureq::Agent, token: &str, r: &SendFiles, key: &[u8], key_url: &str, space_url: &str, hidden: Option<&str>, cancel: &Arc<AtomicBool>) -> Result<(Vec<Value>, Vec<String>), Up> {
    let (mut items, mut mimes) = (vec![], vec![]);
    for p in &r.files {
        if cancel.load(Ordering::SeqCst) { return Err(Up::Stop(CANCELLED.into())); }
        let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| crate::trq!("File").into_owned());
        let meta = std::fs::metadata(p).map_err(|_| format!("{name}: {}", crate::trq!("File not found")))?;
        if meta.len() > shared::limit_bytes() { return Err(crate::trq!(TOO_LARGE).into_owned().into()); }
        let mut data = std::fs::read(p).map_err(|e| format!("{name}: {e}"))?;
        let size = data.len() as u64;
        let mime = shared::mime_of(&name, &data[..data.len().min(64)]);
        let thumb = if mime.starts_with("image/") && hidden.is_some() { thumbnail(&data) } else { None };
        let scr = NewScr::new(&activities::iso_now());
        let tag = scr.seal(&mut data)?;
        let url = upload_blob(agent, token, space_url, &data, Some(&claimed_type(&name)), &r.upload, cancel, true)?;
        drop(data);
        let scr_enc = jose::encrypt_dir_nokid(key, scr.json(&url, &tag).to_string().as_bytes())?;
        let mut item = Item { name_enc: jose::encrypt_dir(key, key_url, name.as_bytes())?, size, mime: mime.clone(), url, scr_enc, dims: None, thumb: None };
        if let (Some((mut png, tw, th, w, h)), Some(hs)) = (thumb, hidden) {
            item.dims = Some((w, h));
            let tscr = NewScr::new(&activities::iso_now());
            let ttag = tscr.seal(&mut png)?;
            // A failed thumbnail does not stop the file.
            match upload_blob(agent, token, hs, &png, None, &r.upload, cancel, false) {
                Ok(turl) => item.thumb = Some((tw, th, turl.clone(), jose::encrypt_dir_nokid(key, tscr.json(&turl, &ttag).to_string().as_bytes())?)),
                // the network: the whole upload waits and starts over (not shared without its thumbnail)
                Err(e @ Up::Net(..)) => return Err(e),
                Err(Up::Stop(e)) if e == CANCELLED => return Err(Up::Stop(e)),
                Err(Up::Stop(e)) => dbg_conn(&format!("thumbnail upload failed: {}", crate::cloud::report::failure_log(&e))),
            }
        }
        items.push(file_item(key_url, &item));
        mimes.push(mime);
    }
    Ok((items, mimes))
}

/// Download + decrypt one file (any size) into `out`, with progress and cancel. Memory stays at one read buffer: the bytes are
/// decrypted as they arrive (`stream::GcmStream`) and the tag is checked at the end (an error leaves a file the caller deletes).
fn fetch_to(agent: &ureq::Agent, token: &str, scr: &Value, key: &str, cancel: &Arc<AtomicBool>, out: &Path) -> Result<(), String> {
    use std::io::Write;
    let loc = st(scr, "loc");
    let plain_get = images::giphy_host(&loc);
    let url = if plain_get { loc.replacen("http://", "https://", 1) } else {
        // The endpoints request goes to the parsed host, the one the check looked at (not text cut out of `loc`).
        let Some(host) = images::token_host_of(&loc) else { return Err("content location is not a Webex host".into()) };
        let ep = call(agent, token, "POST", &format!("https://{host}/v1/download/endpoints"), Some(json!({"endpoints": [loc]}))).map_err(|(c, _, _)| format!("endpoints http {c}"))?;
        Some(st(&ep["endpoints"], &loc)).filter(|u| !u.is_empty()).unwrap_or(loc.clone())
    };
    if !url.starts_with("https://") { return Err("download url is not https".into()); }
    let mut req = agent.get(&url);
    if !plain_get && images::token_host(&url) { req = req.set("Authorization", &format!("Bearer {token}")); }
    let resp = req.call().map_err(|e| match e { ureq::Error::Status(c, _) => format!("http {c}"), e => e.kind().to_string() })?;
    let total = resp.header("content-length").and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
    let mut gcm = if plain_get { None } else {
        if !st(scr, "enc").eq_ignore_ascii_case("A256GCM") { return Err("unsupported content cipher".into()); }
        let (k, iv, tag) = (jose::unb64(&st(scr, "key"))?, jose::unb64(&st(scr, "iv"))?, jose::unb64(&st(scr, "tag")).unwrap_or_default());
        Some((stream::GcmStream::new(&k, &iv, st(scr, "aad").as_bytes(), tag.is_empty())?, tag))
    };
    let mut rd = resp.into_reader().take(shared::DEFAULT_LIMIT_MB * 1024 * 1024 + 16);
    let mut file = std::io::BufWriter::new(std::fs::File::create(out).map_err(|e| e.to_string())?);
    let (mut buf, mut plain) = (vec![0u8; 256 * 1024], Vec::with_capacity(256 * 1024));
    let mut got = 0u64;
    loop {
        if cancel.load(Ordering::SeqCst) { return Err(CANCELLED.into()); }
        let n = rd.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 { break; }
        got += n as u64;
        match &mut gcm {
            Some((g, _)) => { plain.clear(); g.update(&buf[..n], &mut plain); file.write_all(&plain).map_err(|e| e.to_string())?; }
            None => file.write_all(&buf[..n]).map_err(|e| e.to_string())?,
        }
        shared::download_progress(key, got, total.max(got));
    }
    if got == 0 { return Err(crate::trq!("empty file").into_owned()); }
    if let Some((g, tag)) = gcm { g.finish(&tag)?; }
    file.flush().map_err(|e| e.to_string())
}

mod stream;

#[cfg(test)]
mod tests;
