//! Message search over the whole history (the Webex search service, u2c name `argonaut`):
//! - POST `/search`, body keys `query` (encrypted with the search key), `limit`, `searchEncryptionKeyUrl`, `types: ["content"]`
//!   (messages with files only), `sharedInConversationUrls`, `sharedBy`, `endDate` (older results), `sendAsyncResults: true`,
//!   `includeRemoteClusterReferences: true`, `requestId`;
//! - the results arrive as Mercury events `search.response` (`requestId`, `finished`, `searchQueryResponse.activities.items`);
//!   the HTTP answer may carry some already;
//! - the search key: the device registration's `searchEncryptionKeyUrl`, else a new key bound to a key-service resource of
//!   my own.
//!
//! Results that live in another cluster (`breadcrumbs`) are not followed.
use super::*;

/// One message search. `rid` is the request id the answers carry.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SearchQuery {
    pub rid: String, pub text: String,
    /// Conversations to search in ("In:"); empty = every space.
    pub spaces: Vec<String>,
    /// The senders ("From:", `Person.id` or e-mail); empty = anyone.
    pub from: Vec<String>,
    /// Only messages with files.
    pub files: bool,
    /// Only messages sent before this (ISO time, "" = no limit): the next page.
    pub before: String,
}

/// Results asked for at once.
pub const SEARCH_LIMIT: usize = 20;
/// Where the search key's url is kept (in the service map, next to the organisation id).
pub(super) const SEARCH_KEY: &str = "@searchKey";

/// The request body; `query` is the encrypted text (`None` = none typed).
fn search_body(q: &SearchQuery, query: Option<&str>, key_url: &str, urls: &[String], from: &[String]) -> Value {
    let mut b = json!({"limit": SEARCH_LIMIT, "searchEncryptionKeyUrl": key_url, "includeRemoteClusterReferences": true,
        "sendAsyncResults": true, "requestId": q.rid});
    if let Some(x) = query { b["query"] = json!(x); }
    if q.files { b["types"] = json!(["content"]); }
    if !urls.is_empty() { b["sharedInConversationUrls"] = json!(urls); }
    if !from.is_empty() { b["sharedBy"] = json!(from); }
    if !q.before.is_empty() { b["endDate"] = json!(q.before); }
    b
}

/// A `search.response` event's data (or the HTTP answer) -> (request id, finished, activities).
fn search_answer(data: &Value) -> (String, bool, Vec<Value>) {
    let d = if data["data"].is_object() { &data["data"] } else { data };
    let acts = [&d["searchQueryResponse"]["activities"]["items"], &d["activities"]["items"]].into_iter().find_map(Value::as_array).cloned().unwrap_or_default();
    (st(d, "requestId"), d["finished"].as_bool().unwrap_or(false), acts)
}

impl Session {
    /// The url of the key search texts are encrypted with; a new key is bound to me when the registration named none.
    fn search_key(&mut self) -> Result<String, String> {
        if let Some(u) = self.svc.get(SEARCH_KEY).filter(|u| !u.is_empty()).cloned() {
            if self.key(&u).is_ok() { return Ok(u); }
        }
        let v = self.kms_call(json!({"method": "create", "uri": "/keys", "count": 1}))?;
        let k = &v["keys"][0];
        let uri = st(k, "uri");
        self.keys.insert(uri.clone(), jose::oct_key(&k["jwk"])?);
        self.kms_call(json!({"method": "create", "uri": "/resources", "userIds": [self.user], "keyUris": [uri]}))?;
        self.svc.insert(SEARCH_KEY.into(), uri.clone());
        Ok(uri)
    }

    /// Starts a message search (read-only); answered with `Resp::Found`, the last one `done`.
    pub(super) fn search_messages(&mut self, q: &SearchQuery) -> Result<(), String> {
        let r = self.search_start(q);
        if r.is_err() { let _ = self.out.send(Resp::Found(q.rid.clone(), vec![], true)); }
        r
    }

    fn search_start(&mut self, q: &SearchQuery) -> Result<(), String> {
        if self.svc.get("argonaut").is_none_or(|u| u.is_empty()) { return Err("no search service".into()); }
        let key_url = self.search_key()?;
        let text = q.text.trim();
        let query = if text.is_empty() { None } else { Some(jose::encrypt_dir(&self.key(&key_url)?, &key_url, text.as_bytes())?) };
        let urls: Vec<String> = q.spaces.iter().map(|id| self.typing.conv_url.get(id).cloned()
            .unwrap_or_else(|| self.url("conversation", &format!("/conversations/{id}")))).collect();
        let from: Vec<String> = q.from.iter().map(|p| self.direct_uuid(p, false)).collect::<Result<_, _>>()?;
        let v = self.http("POST", &self.url("argonaut", "/search"), Some(search_body(q, query.as_deref(), &key_url, &urls, &from)))?;
        let (_, _, acts) = search_answer(&v);
        if !acts.is_empty() { self.search_hits(q.rid.clone(), &acts, false); }
        Ok(())
    }

    /// A `search.response` Mercury event.
    pub(super) fn search_event(&mut self, data: &Value) {
        let (rid, done, acts) = search_answer(data);
        if !rid.is_empty() { self.search_hits(rid, &acts, done); }
    }

    /// Decrypts the found activities (of spaces I know) and hands them to the UI.
    fn search_hits(&mut self, rid: String, acts: &[Value], done: bool) {
        let queued = self.img_jobs.len();
        let mut hits = vec![];
        for a in acts {
            let space = st(&a["target"], "id");
            let Some(key_url) = self.spaces.get(&space).map(|s| s.key_url.clone()) else { continue };
            if let Some(m) = self.activity(a, &key_url) { hits.push((space, m)); }
        }
        self.img_jobs.truncate(queued); // the result list shows no pictures; opening the chat loads them
        let _ = self.out.send(Resp::Found(rid, hits, done));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_request_has_the_official_keys() {
        let q = SearchQuery { rid: "r".into(), text: "budget".into(), ..Default::default() };
        let b = search_body(&q, Some("JWE"), "kms://k", &[], &[]);
        assert_eq!(b, json!({"query": "JWE", "limit": 20, "searchEncryptionKeyUrl": "kms://k", "includeRemoteClusterReferences": true, "sendAsyncResults": true, "requestId": "r"}));
        let q = SearchQuery { files: true, before: "2026-01-01T00:00:00.000Z".into(), ..q };
        let b = search_body(&q, None, "kms://k", &["https://c/1".into()], &["u-1".into()]);
        assert!(b.get("query").is_none());
        assert_eq!((&b["types"], &b["sharedInConversationUrls"], &b["sharedBy"], &b["endDate"]),
            (&json!(["content"]), &json!(["https://c/1"]), &json!(["u-1"]), &json!("2026-01-01T00:00:00.000Z")));
    }

    #[test]
    fn answers_are_read_from_the_event_and_the_http_body() {
        let a = json!({"id": "a"});
        let ev = json!({"eventType": "search.response", "requestId": "r", "sequence": 0, "finished": true, "searchQueryResponse": {"activities": {"items": [a]}}});
        assert_eq!(search_answer(&ev), ("r".into(), true, vec![a.clone()]));
        assert_eq!(search_answer(&json!({"activities": {"items": [a]}})), (String::new(), false, vec![a.clone()]));
        assert_eq!(search_answer(&json!({"data": {"requestId": "r", "finished": false}})), ("r".into(), false, vec![]));
    }
}
