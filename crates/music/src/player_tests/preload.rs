use std::{sync::Arc, time::Duration};

use crate::MusicEvent;

use super::support::{FakeResolver, event_for, media_server, player, pump_until};

#[tokio::test]
async fn preload_resolves_and_opens_head_buffer_reused_by_play() {
    let media = media_server(Duration::ZERO).await;
    let resolver = Arc::new(FakeResolver::one(
        "next-song",
        media.url.clone(),
        media.size,
        Some(0.0),
    ));
    let mut io = player(Arc::clone(&resolver));
    io.commands
        .send(crate::MusicCommand::Preload {
            track: "next-song".into(),
        })
        .await
        .unwrap();
    tokio::time::timeout(Duration::from_secs(2), async {
        while media.requests.load(std::sync::atomic::Ordering::Acquire) == 0 {
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
    })
    .await
    .unwrap();
    tokio::time::sleep(Duration::from_millis(30)).await;
    assert_eq!(resolver.calls(), 1);

    io.commands
        .send(crate::MusicCommand::Play {
            generation: 20,
            track: "next-song".into(),
            at: Duration::ZERO,
        })
        .await
        .unwrap();
    let (events, samples) = pump_until(&mut io, |events, _| {
        event_for(events, 20, |event| {
            matches!(event, MusicEvent::Ended { .. })
        })
    })
    .await;

    assert_eq!(resolver.calls(), 1);
    assert_eq!(samples.len(), 96_000);
    assert!(event_for(&events, 20, |event| matches!(
        event,
        MusicEvent::Started { .. }
    )));
}
