//! What re-ofscp v31 changed on the wire, read by the client: a call
//! channel's summary is `{"state": …}` (§9.6), and a notification says what
//! it is about in its `subject` (§10.1).

use ofscp_core::wire::{CallSummary, ChannelType, ChannelsResponse, NotificationSubject};

use crate::common::world;

#[test]
fn a_listing_with_a_call_channel_as_v31_serves_it_reads() {
    // As re-ofscp v31 lists a call channel an earlier release made.
    let listing = serde_json::json!({"items": [
        {"id": "chn_1", "groupId": "grp_1", "name": "general", "type": "text",
         "tier": "group", "createdAt": "2026-12-01T10:00:00Z",
         "updatedAt": "2026-12-01T10:00:00Z", "metadata": []},
        {"id": "chn_2", "groupId": "grp_1", "name": "voice", "type": "call",
         "tier": "group", "call": {"state": "inactive"},
         "createdAt": "2026-12-01T10:00:00Z", "updatedAt": "2026-12-01T10:00:00Z",
         "metadata": []}
    ]});
    let read: ChannelsResponse = serde_json::from_value(listing).expect("the listing reads");
    assert_eq!(read.items.len(), 2);
    assert_eq!(read.items[1].kind, ChannelType::Call);
    assert_eq!(read.items[1].call, Some(CallSummary::inactive()));
    assert_eq!(read.items[0].call, None);
}

#[tokio::test]
async fn a_call_channel_is_listed_with_no_call_going() {
    let w = world().await;
    let voice = w.provider.create_call_channel(&w.group, "voice");
    let channels = w.alice.channels(&w.group).await.expect("the channels");
    let listed = channels
        .iter()
        .find(|c| c.id == voice)
        .expect("the call channel is listed");
    assert_eq!(listed.kind, ChannelType::Call);
    assert_eq!(listed.call, Some(CallSummary::inactive()));
    let general = channels.iter().find(|c| c.id == w.channel).unwrap();
    assert_eq!(general.call, None, "a text channel has no call summary");
}

#[tokio::test]
async fn a_mentions_notification_leads_to_its_message() {
    let w = world().await;
    let bob = w.provider.add_user("bob", "a-password-for-bob");
    w.provider.add_member(&w.group, &bob, "member");
    let text = format!("over to you @{}", w.alice.identity().actor());
    let posted = w.provider.post_as(&bob, &w.group, &w.channel, &text);

    let answer = w
        .alice
        .notifications(None, None, None)
        .await
        .expect("the notifications");
    let [notification] = &answer.items[..] else {
        panic!("one notification: {:?}", answer.items);
    };
    assert_eq!(notification.author, bob);
    assert_eq!(
        notification.subject,
        NotificationSubject::Message {
            source_message_id: posted.id,
            channel_id: w.channel.clone(),
            group_id: w.group.clone(),
        }
    );
    // On the wire the subject's members are the notification's own.
    let wire = serde_json::to_value(notification).unwrap();
    assert_eq!(wire["channelId"], w.channel.as_str());
    assert!(wire.get("subject").is_none());
}
