//! YouTube Music through the Innertube API (`rustypipe`): search and AAC
//! stream URLs, which Windows plays without codec packs (WebM/Opus it cannot).
//! All calls block; run them off the UI thread.

use std::{sync::OnceLock, time::Duration};

use rustypipe::{client::RustyPipe, model::AudioFormat, param::StreamFilter};
use tokio::runtime::{Builder, Runtime};

const TIMEOUT: Duration = Duration::from_secs(12);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Track {
    pub id: String,
    pub title: String,
    pub artist: String,
}

fn runtime() -> Option<&'static Runtime> {
    static RT: OnceLock<Option<Runtime>> = OnceLock::new();
    RT.get_or_init(|| Builder::new_multi_thread().worker_threads(2).enable_all().build().ok()).as_ref()
}

fn client() -> &'static RustyPipe {
    static C: OnceLock<RustyPipe> = OnceLock::new();
    C.get_or_init(RustyPipe::new)
}

pub fn search(query: &str) -> Vec<Track> {
    let query = query.trim();
    let Some(rt) = runtime().filter(|_| !query.is_empty()) else {
        return Vec::new();
    };
    match rt.block_on(async { tokio::time::timeout(TIMEOUT, client().query().music_search_tracks(query)).await }) {
        Ok(Ok(found)) => found
            .items
            .items
            .into_iter()
            .take(20)
            .map(|t| Track { artist: t.artists.first().map(|a| a.name.clone()).unwrap_or_default(), title: t.name, id: t.id })
            .collect(),
        _ => Vec::new(),
    }
}

pub fn stream_url(id: &str) -> Option<String> {
    let filter = StreamFilter::new().audio_formats(&[AudioFormat::M4a]);
    let player = runtime()?
        .block_on(async { tokio::time::timeout(TIMEOUT, client().query().player(id)).await })
        .ok()?
        .ok()?;
    player.select_audio_stream(&filter).map(|a| a.url.clone())
}

pub fn thumbnail(id: &str) -> Option<Vec<u8>> {
    let http = reqwest::blocking::Client::builder().timeout(Duration::from_secs(6)).build().ok()?;
    let r = http.get(format!("https://i.ytimg.com/vi/{id}/hqdefault.jpg")).send().ok()?.error_for_status().ok()?;
    r.bytes().ok().map(|b| b.to_vec())
}
