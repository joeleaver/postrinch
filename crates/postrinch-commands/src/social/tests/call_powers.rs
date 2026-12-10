//! What a person may do to others in a place's call.

use super::*;
use crate::CallPowers;

#[test]
fn call_powers_follow_the_channel_then_the_group_then_moderate() {
    let world = world();
    let powers = |w: &World| w.commands.social_place(ADA, GENERAL).unwrap().call_powers;
    world.group_permissions(GROUP, Some("member"), json!({}));
    assert_eq!(powers(&world), CallPowers::default(), "a member: none");

    // Whoever moderates has every call action the group doesn't name.
    world.group_permissions(GROUP, Some("member"), json!({ "moderate": ["member"] }));
    let all = CallPowers {
        mute: true,
        deafen: true,
        remove: true,
        move_out: true,
        end: true,
    };
    assert_eq!(powers(&world), all);

    // The group's own call action wins over moderate, and the channel's
    // over the group's.
    world.group_permissions(
        GROUP,
        Some("member"),
        json!({ "moderate": ["member"], "call:end": ["admin"], "call:mute": ["admin"] }),
    );
    world.channel_permissions(GENERAL, json!({ "call:mute": ["member"] }));
    let p = powers(&world);
    assert!(!p.end && p.mute && p.deafen && p.remove && p.move_out);
    assert!(p.over_people());

    // Nobody moderates a private conversation's call.
    assert_eq!(
        world.commands.social_place(ADA, DM).unwrap().call_powers,
        CallPowers::default()
    );
}
