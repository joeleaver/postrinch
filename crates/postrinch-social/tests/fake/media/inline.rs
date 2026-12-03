//! An article's pictures placed in its body: the draft names each by its
//! place among its files, and the provider is sent the ids their uploads
//! gave them (§5.3 *Inline attachments*).

use postrinch_store::{ContentKind, SocialChange, SocialContent, SocialPost};

use super::{attached, bytes, file};
use crate::common::{channel_uri, home};
use crate::outbox::{kept_sent, queue, send};

#[tokio::test]
async fn an_articles_body_names_its_pictures_by_their_uploaded_ids() {
    let h = home().await;
    let (_bob, group, channel) = h.bob_with_group();
    let place = channel_uri(&h.provider, &group, &channel);
    h.add().await;
    let dir = tempfile::tempdir().unwrap();
    let cover = attached(&file(dir.path(), "cover.png", &bytes(1, 512)), "image/png");
    let first = attached(&file(dir.path(), "a.png", &bytes(2, 512)), "image/png");
    let second = attached(&file(dir.path(), "b.png", &bytes(3, 512)), "image/png");
    let after = attached(&file(dir.path(), "take.mp4", &bytes(4, 512)), "video/mp4");
    let article = SocialChange::Post(SocialPost {
        kind: ContentKind::Article,
        reply_to: None,
        content: SocialContent {
            body: "Second ![B](attachment:draft.1)\n\nFirst ![A](attachment:draft.0)\n".into(),
            title: Some("Pictures".into()),
            tags: vec!["dsp".into()],
            cover: Some(cover),
            attachments: vec![first, second, after],
        },
    });
    queue(&h, "c1", &place, &article);
    assert_eq!(send(&h).await.sent, 1);

    let sent = &h.provider.messages(&group, &channel)[0];
    let ids: Vec<&str> = sent.attachments.iter().map(|a| a.id.as_str()).collect();
    // The cover first, then the draft's files in order.
    assert_eq!(ids.len(), 4);
    let names: Vec<&str> = sent
        .attachments
        .iter()
        .map(|a| a.filename.as_deref().unwrap_or_default())
        .collect();
    assert_eq!(names, ["cover.png", "a.png", "b.png", "take.mp4"]);
    let text = &sent.content.as_ref().unwrap().text;
    assert_eq!(
        text,
        &format!(
            "Second ![B](attachment:{})\n\nFirst ![A](attachment:{})\n",
            ids[2], ids[1]
        )
    );
    assert_eq!(sent.cover.as_ref().map(|c| c.as_str()), Some(ids[0]));
    let kept = kept_sent(&h, &place, "c1");
    assert_eq!(kept.message["content"]["text"], text.as_str());
}
